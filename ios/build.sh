#!/bin/sh
# Build the iPhone app, ytm-ios:
#   ios/build.sh sim            Aeri.app for the simulator (debug), in target/ios/app-sim
#   ios/build.sh ipa            two unsigned apps to sideload, in target/ios:
#                               ytm-ios-full.ipa, with the widgets (two app IDs), and
#                               ytm-ios-small.ipa, the app alone (one app ID)
# A sideloading tool (AltStore, SideStore, Sideloadly) signs the .ipa with your Apple ID.
# AERI_BUNDLE_ID sets another bundle identifier.
set -e
cd "$(dirname "$0")/.."

kind=${1:-ipa}
id=${AERI_BUNDLE_ID:-io.github.grapedjuice.aeri.ios}
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
# Each release needs its own version, or an app source (ios/source.py) and whoever installed
# from it can't tell two builds apart: Aeri 0.5.0, iPhone build 3, is 0.5.3. Raise the number in
# ios/BUILD for each release, and keep it under 100.
build=$(cat ios/BUILD)
release=${version%.*}.$(( ${version##*.} * 100 + build ))
# A test build between two releases gets its own, such as AERI_RELEASE=0.5.109.1.
release=${AERI_RELEASE:-$release}
export IPHONEOS_DEPLOYMENT_TARGET=17.0
# rquickjs makes its bindings with Xcode's libclang.
export LIBCLANG_PATH="$(xcode-select -p)/Toolchains/XcodeDefault.xctoolchain/usr/lib"
# Never looks for desktop updates to install.
export YTM_LOCAL_BUILD=1

case $kind in
    sim) target=aarch64-apple-ios-sim; profile=debug; flag=; sdk=iphonesimulator; platform=iPhoneSimulator; out=target/ios/app-sim ;;
    ipa) target=aarch64-apple-ios; profile=release; flag=--release; sdk=iphoneos; platform=iPhoneOS; out=target/ios/Payload ;;
    *) echo "usage: $0 [sim|ipa]"; exit 1 ;;
esac

cargo build $flag --target $target --target-dir target/ios

app=$out/Aeri.app
rm -rf "$app"
mkdir -p "$app"
cp "target/ios/$target/$profile/ytm-rs" "$app/ytm-rs"
sed -e "s/@VERSION@/$release/g" -e "s/@BUNDLE_ID@/$id/g" -e "s/@PLATFORM@/$platform/g" ios/Info.plist > "$app/Info.plist"

# The app icon: iOS wants 1024 px with no transparency, and rounds the corners itself. Those in
# ios/icons can take its place (Settings › App icon), by the names in src/appicon.rs: they're
# assets/icon/variants drawn out to the edges.
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/Assets.xcassets"
echo '{"info":{"author":"xcode","version":1}}' > "$tmp/Assets.xcassets/Contents.json"
icon() { # <name> <png>
    set=$tmp/Assets.xcassets/$1.appiconset
    mkdir -p "$set"
    cp "$2" "$set/icon.png"
    echo '{"images":[{"filename":"icon.png","idiom":"universal","platform":"ios","size":"1024x1024"}],"info":{"author":"xcode","version":1}}' > "$set/Contents.json"
}
icon AppIcon ios/icon-1024.png
others=
for f in ios/icons/*.png; do
    name=$(basename "$f" .png)
    icon "$name" "$f"
    others="$others --alternate-app-icon $name"
done
xcrun actool "$tmp/Assets.xcassets" --compile "$app" --platform $sdk --minimum-deployment-target 17.0 \
    --optimization space --app-icon AppIcon $others --output-partial-info-plist "$tmp/icon.plist" >/dev/null
/usr/libexec/PlistBuddy -c "Merge $tmp/icon.plist" "$app/Info.plist"
plutil -lint "$app/Info.plist" >/dev/null

ios/widget/build.sh "$app" $sdk "$id"

if [ "$kind" = sim ]; then
    codesign --force --sign - "$app"
    echo "Made $app"
else
    # Signed by nobody, but with what it asks for: a sideloading tool reads that from here, and
    # without it the app and its widgets would get no App Group to share.
    sed "s/@GROUP@/group.$id/" ios/widget/groups.entitlements > "$tmp/groups.entitlements"
    codesign --force --sign - --entitlements "$tmp/groups.entitlements" "$app"
    cd target/ios
    rm -f ytm-ios.ipa ytm-ios-full.ipa ytm-ios-small.ipa
    zip -qry ytm-ios-full.ipa Payload
    # The small one: no widgets, so no App Group to share with them either. The Shortcuts
    # actions are the app's own and stay.
    rm -rf small && mkdir -p small && cp -R Payload small/
    rm -rf small/Payload/Aeri.app/PlugIns
    /usr/libexec/PlistBuddy -c "Delete :AeriAppGroup" small/Payload/Aeri.app/Info.plist
    codesign --force --sign - small/Payload/Aeri.app
    (cd small && zip -qry ../ytm-ios-small.ipa Payload)
    for f in ytm-ios-full.ipa ytm-ios-small.ipa; do echo "Made target/ios/$f ($(du -h $f | cut -f1))"; done
fi
