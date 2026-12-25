#!/bin/sh
# Puts the widgets into an app made by ios/build.sh, which calls this:
#   ios/widget/build.sh <Aeri.app> <iphonesimulator|iphoneos> <the app's bundle identifier>
# It also writes down both sides' buttons (App Intents) where the system looks for them, as Xcode does.
set -e
app=$1 sdk=$2 id=$3
cd "$(dirname "$0")"
case $app in /*) ;; *) app=../../$app ;; esac

target=arm64-apple-ios17.0
[ "$sdk" = iphonesimulator ] && target=$target-simulator
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
value() { /usr/libexec/PlistBuddy -c "Print $1" "$app/Info.plist"; }

appex=$app/PlugIns/AeriWidgets.appex
mkdir -p "$appex"
sed -e "s/@VERSION@/$(value CFBundleShortVersionString)/g" -e "s/@BUNDLE_ID@/$id/g" -e "s/@NAME@/$(value CFBundleDisplayName)/g" \
    -e "s/@PLATFORM@/$(value CFBundleSupportedPlatforms:0)/g" Info.plist > "$appex/Info.plist"
plutil -lint "$appex/Info.plist" >/dev/null
sed "s/@GROUP@/group.$id/" groups.entitlements > "$tmp/groups.entitlements"

# What the compiler has to note down of these types for the App Intents.
echo '["AppIntent","AppEntity","AppEnum","EntityQuery","DynamicOptionsProvider","AppShortcutsProvider","AppIntentsPackage"]' > "$tmp/protocols.json"

swift() { # <module> <sources and flags…>
    module=$1; shift
    xcrun --sdk $sdk swiftc -target $target -swift-version 5 -O -wmo -parse-as-library -module-name $module \
        -emit-const-values-path "$tmp/$module.swiftconstvalues" -Xfrontend -const-gather-protocols-file -Xfrontend "$tmp/protocols.json" "$@"
}

intents() { # <module> <bundle> <sources…>
    module=$1 bundle=$2; shift 2
    for s in "$@"; do echo "$PWD/$s"; done > "$tmp/$module.sources"
    echo "$tmp/$module.swiftconstvalues" > "$tmp/$module.values"
    xcrun appintentsmetadataprocessor --output "$bundle" --toolchain-dir "$(xcode-select -p)/Toolchains/XcodeDefault.xctoolchain" \
        --module-name $module --sdk-root "$(xcrun --sdk $sdk --show-sdk-path)" --xcode-version "$(xcodebuild -version | sed -n 's/^Build version //p')" \
        --platform-family iOS --deployment-target 17.0 --target-triple $target --source-file-list "$tmp/$module.sources" \
        --swift-const-vals-list "$tmp/$module.values" --force >"$tmp/$module.log" 2>&1 || { cat "$tmp/$module.log"; exit 1; }
    [ -s "$bundle/Metadata.appintents/extract.actionsdata" ] || { cat "$tmp/$module.log"; echo "no App Intents found in $module"; exit 1; }
}

# The simulator reads entitlements from the program itself (see build.rs).
sim=
[ "$sdk" = iphonesimulator ] && sim="-Xlinker -sectcreate -Xlinker __TEXT -Xlinker __entitlements -Xlinker $tmp/groups.entitlements"
swift AeriWidgets -application-extension Shared.swift Widgets.swift Control.swift -o "$appex/AeriWidgets" -Xlinker -e -Xlinker _NSExtensionMain $sim
intents AeriWidgets "$appex" Shared.swift Widgets.swift Control.swift

# The app's side is compiled into it by build.rs; here only what it declares is looked at.
swift AeriApp -D AERI_APP -c Shared.swift App.swift Resume.swift Siri.swift -o "$tmp/app.o"
intents AeriApp "$app" Shared.swift App.swift Resume.swift Siri.swift

# What Siri learns the phrases of Siri.swift from, as Xcode makes it.
mkdir -p "$tmp/ssu"
xcrun appintentsnltrainingprocessor --infoplist-path "$app/Info.plist" --temp-dir-path "$tmp/ssu" --bundle-id "$id" \
    --product-path "$app" --extracted-metadata-path "$app/Metadata.appintents" --archive-ssu-assets >"$tmp/ssu.log" 2>&1 || { cat "$tmp/ssu.log"; exit 1; }
[ -z "$AERI_SHOW_SSU" ] || cat "$tmp/ssu.log"

codesign --force --sign - --entitlements "$tmp/groups.entitlements" "$appex"
