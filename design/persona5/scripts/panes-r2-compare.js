// The round's comparison picture, from panes-r2.sh's stills: osascript -l JavaScript panes-r2-compare.js STILLS OUT.png
ObjC.import('AppKit');
function run([T, OUT]) {
  const W = 1960, H = 2790;
  const rep = $.NSBitmapImageRep.alloc.initWithBitmapDataPlanesPixelsWidePixelsHighBitsPerSampleSamplesPerPixelHasAlphaIsPlanarColorSpaceNameBytesPerRowBitsPerPixel(null, W, H, 8, 4, true, false, $.NSDeviceRGBColorSpace, 0, 0);
  $.NSGraphicsContext.setCurrentContext($.NSGraphicsContext.graphicsContextWithBitmapImageRep(rep));
  $.NSGraphicsContext.currentContext.imageInterpolation = 3;
  $.NSColor.colorWithSRGBRedGreenBlueAlpha(.18, .18, .18, 1).set; $.NSRectFill($.NSMakeRect(0, 0, W, H));
  const text = (t, x, y, s) => {
    const a = $.NSMutableDictionary.alloc.init;
    a.setObjectForKey($.NSFont.boldSystemFontOfSize(s), $.NSFontAttributeName); a.setObjectForKey($.NSColor.whiteColor, $.NSForegroundColorAttributeName);
    $(t).drawAtPointWithAttributes($.NSMakePoint(x, H - y - s * 1.25), a);
  };
  // The part `from` (x, y, w, h in the picture's pixels) at (x, y), w × h.
  const pic = (p, x, y, w, h, from) => {
    const r = $.NSBitmapImageRep.imageRepWithContentsOfFile(T + '/' + p + '.png'); if (r.isNil()) throw new Error(p);
    const i = $.NSImage.alloc.initWithSize($.NSMakeSize(r.pixelsWide, r.pixelsHigh)); r.size = i.size; i.addRepresentation(r);
    const f = from || [0, 0, r.pixelsWide, r.pixelsHigh];
    i.drawInRectFromRectOperationFraction($.NSMakeRect(x, H - y - h, w, h), $.NSMakeRect(f[0], r.pixelsHigh - f[1] - f[3], f[2], f[3]), 2, 1);
  };
  const all = [['B', "Round 1's B"], ['1', "Subtle: 1, the notice's own edge"], ['2', "Medium: 1.6, the palette's own edge (recommended)"], ['3', 'Strong: 2.6']];
  all.forEach(([v, t], i) => { const x = 10 + i % 2 * 980, y = (i >> 1) * 655; text(t, x, y + 8, 26); pic(v + '-main', x, y + 48, 960, 600); });
  text('Close up, at twice the size: the left side at the gap, and the top right corner', 10, 1320, 26);
  all.forEach(([v, t], i) => {
    const x = 10 + i * 490; text(t.split(':')[0], x, 1360, 20);
    pic(v + '-main', x, 1390, 470, 270, [10, 440, 470, 270]); pic(v + '-main', x, 1670, 470, 230, [1445, 60, 470, 230]);
  });
  text("The same paper, at the palette's 1.6", 10, 1925, 26); pic('2-palette', 10, 1965, 960, 815, [470, 76, 960, 815]);
  text("The same paper, at the notice's 1", 990, 1925, 26); pic('2-notice', 990, 1965, 960, 430, [40, 770, 960, 430]);
  rep.representationUsingTypeProperties(4, $.NSDictionary.dictionary).writeToFileAtomically(OUT, true);
}