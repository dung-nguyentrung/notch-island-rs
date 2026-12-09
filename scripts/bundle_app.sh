#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
APP_NAME="NotchIsland"
BUNDLE_DIR="$ROOT_DIR/dist/${APP_NAME}.app"
CONTENTS="$BUNDLE_DIR/Contents"
MACOS_DIR="$CONTENTS/MacOS"
RES_DIR="$CONTENTS/Resources"

echo "🦀 Building release binary..."
cd "$ROOT_DIR"
source "$HOME/.cargo/env" 2>/dev/null || true
cargo build --release

echo "📦 Creating ${APP_NAME}.app bundle..."
rm -rf "$BUNDLE_DIR"
mkdir -p "$MACOS_DIR" "$RES_DIR"
cp "$ROOT_DIR/target/release/rust-dynamic-island" "$MACOS_DIR/$APP_NAME"
chmod +x "$MACOS_DIR/$APP_NAME"

# Generate crisp 1024x1024 Apple-style AppIcon.icns using native macOS AppKit + iconutil
ICONSET_DIR="$ROOT_DIR/dist/AppIcon.iconset"
rm -rf "$ICONSET_DIR"
mkdir -p "$ICONSET_DIR"

swift - "$ICONSET_DIR/icon_1024.png" <<'SWIFT'
import AppKit

let outPath = CommandLine.arguments[1]
let size = NSSize(width: 1024, height: 1024)
let img = NSImage(size: size)
img.lockFocus()

// 1. macOS squircle background (deep space black-to-charcoal gradient)
let bgRect = NSRect(x: 64, y: 64, width: 896, height: 896)
let bgPath = NSBezierPath(roundedRect: bgRect, xRadius: 205, yRadius: 205)
let bgGrad = NSGradient(
    starting: NSColor(srgbRed: 0.14, green: 0.16, blue: 0.22, alpha: 1.0),
    ending: NSColor(srgbRed: 0.04, green: 0.05, blue: 0.08, alpha: 1.0)
)!
bgGrad.draw(in: bgPath, angle: -90)

NSColor(srgbRed: 1, green: 1, blue: 1, alpha: 0.14).setStroke()
bgPath.lineWidth = 6
bgPath.stroke()

// 2. Pure OLED Black Dynamic Island pill in center
let pillRect = NSRect(x: 152, y: 372, width: 720, height: 280)
let pillPath = NSBezierPath(roundedRect: pillRect, xRadius: 140, yRadius: 140)
NSColor.black.setFill()
pillPath.fill()
NSColor(srgbRed: 1, green: 1, blue: 1, alpha: 0.20).setStroke()
pillPath.lineWidth = 5
pillPath.stroke()

// 3. Left squircle music artwork icon
let artRect = NSRect(x: 214, y: 432, width: 160, height: 160)
let artPath = NSBezierPath(roundedRect: artRect, xRadius: 42, yRadius: 42)
let artGrad = NSGradient(
    starting: NSColor(srgbRed: 1.0, green: 0.22, blue: 0.38, alpha: 1.0),
    ending: NSColor(srgbRed: 0.56, green: 0.28, blue: 0.96, alpha: 1.0)
)!
artGrad.draw(in: artPath, angle: 135)

// 4. Right vibrant 5-bar Apple waveform equalizer
let heights: [CGFloat] = [56, 118, 152, 92, 64]
let barW: CGFloat = 24
let gap: CGFloat = 20
let startX: CGFloat = 576
for (i, h) in heights.enumerated() {
    let t = CGFloat(i) / CGFloat(heights.count - 1)
    let col = NSColor(
        srgbRed: 1.0 - 0.65 * t,
        green: 0.28 + 0.54 * t,
        blue: 0.45 + 0.55 * t,
        alpha: 1.0
    )
    let bx = startX + CGFloat(i) * (barW + gap)
    let by = 512 - h * 0.5
    let bp = NSBezierPath(roundedRect: NSRect(x: bx, y: by, width: barW, height: h), xRadius: barW * 0.5, yRadius: barW * 0.5)
    col.setFill()
    bp.fill()
}

img.unlockFocus()

if let tiff = img.tiffRepresentation,
   let rep = NSBitmapImageRep(data: tiff),
   let png = rep.representation(using: .png, properties: [:]) {
    try! png.write(to: URL(fileURLWithPath: outPath))
}
SWIFT

for sz in 16 32 128 256 512; do
    sips -z $sz $sz "$ICONSET_DIR/icon_1024.png" --out "$ICONSET_DIR/icon_${sz}x${sz}.png" >/dev/null
    sz2=$((sz * 2))
    sips -z $sz2 $sz2 "$ICONSET_DIR/icon_1024.png" --out "$ICONSET_DIR/icon_${sz}x${sz}@2x.png" >/dev/null
done
rm -f "$ICONSET_DIR/icon_1024.png"
iconutil -c icns "$ICONSET_DIR" -o "$RES_DIR/AppIcon.icns"
rm -rf "$ICONSET_DIR"

cat > "$CONTENTS/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key>
    <string>en</string>
    <key>CFBundleDisplayName</key>
    <string>NotchIsland</string>
    <key>CFBundleExecutable</key>
    <string>NotchIsland</string>
    <key>CFBundleIconFile</key>
    <string>AppIcon</string>
    <key>CFBundleIdentifier</key>
    <string>com.dungnguyentrung.notch-island</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>CFBundleName</key>
    <string>NotchIsland</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>1.0.0</string>
    <key>CFBundleVersion</key>
    <string>1</string>
    <key>LSMinimumSystemVersion</key>
    <string>12.0</string>
    <key>LSUIElement</key>
    <true/>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>NSAppleEventsUsageDescription</key>
    <string>NotchIsland uses Apple Events to display Now Playing media and incoming call alerts.</string>
</dict>
</plist>
PLIST

echo "✍️  Ad-hoc signing ${APP_NAME}.app..."
codesign --force --deep --sign - "$BUNDLE_DIR"

echo "✅ Built $BUNDLE_DIR"
if [[ "${1:-}" == "--install" ]]; then
    echo "📲 Installing to /Applications/${APP_NAME}.app..."
    rm -rf "/Applications/${APP_NAME}.app"
    cp -R "$BUNDLE_DIR" "/Applications/${APP_NAME}.app"
    echo "🚀 Installed! Launch anytime via Spotlight -> NotchIsland"
fi
