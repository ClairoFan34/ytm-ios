#!/bin/sh
# Puts the share sheet's button into an app made by ios/build.sh, which calls this:
#   ios/share/build.sh <Aeri.app> <iphonesimulator|iphoneos> <the app's bundle identifier>
set -e
app=$1 sdk=$2 id=$3
cd "$(dirname "$0")"
case $app in /*) ;; *) app=../../$app ;; esac

target=arm64-apple-ios17.0
[ "$sdk" = iphonesimulator ] && target=$target-simulator
value() { /usr/libexec/PlistBuddy -c "Print $1" "$app/Info.plist"; }

appex=$app/PlugIns/AeriShare.appex
mkdir -p "$appex"
sed -e "s/@VERSION@/$(value CFBundleShortVersionString)/g" -e "s/@BUNDLE_ID@/$id/g" -e "s/@NAME@/$(value CFBundleDisplayName)/g" \
    -e "s/@PLATFORM@/$(value CFBundleSupportedPlatforms:0)/g" Info.plist > "$appex/Info.plist"
plutil -lint "$appex/Info.plist" >/dev/null
xcrun --sdk $sdk clang -target $target -Os -fobjc-arc -fmodules -Wall -Wno-undeclared-selector -fapplication-extension \
    -framework UIKit -framework UniformTypeIdentifiers -e _NSExtensionMain share.m -o "$appex/AeriShare"
codesign --force --sign - "$appex"
