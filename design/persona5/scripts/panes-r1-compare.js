// The round's comparison picture, put together from panes-r1.sh's stills in T/s5 and the gap crops in T: osascript -l JavaScript.
ObjC.import('AppKit');
const T='/private/var/folders/bl/xbf3wnps2198jptlzrt8_xlw0000gn/T/opencode/p5panes/';
const W=1960,H=2130;
const rep=$.NSBitmapImageRep.alloc.initWithBitmapDataPlanesPixelsWidePixelsHighBitsPerSampleSamplesPerPixelHasAlphaIsPlanarColorSpaceNameBytesPerRowBitsPerPixel(null,W,H,8,4,true,false,$.NSDeviceRGBColorSpace,0,0);
$.NSGraphicsContext.saveGraphicsState;
$.NSGraphicsContext.setCurrentContext($.NSGraphicsContext.graphicsContextWithBitmapImageRep(rep));
$.NSGraphicsContext.currentContext.imageInterpolation=3;
$.NSColor.colorWithSRGBRedGreenBlueAlpha(.18,.18,.18,1).set; $.NSRectFill($.NSMakeRect(0,0,W,H));
function text(t,x,y,s){const a=$.NSMutableDictionary.alloc.init;a.setObjectForKey($.NSFont.boldSystemFontOfSize(s),$.NSFontAttributeName);a.setObjectForKey($.NSColor.whiteColor,$.NSForegroundColorAttributeName);$(t).drawAtPointWithAttributes($.NSMakePoint(x,H-y-s*1.25),a);}
function pic(p,x,y,w,h){const i=$.NSImage.alloc.initWithContentsOfFile(T+p);if(i.isNil())throw new Error(p);i.drawInRectFromRectOperationFraction($.NSMakeRect(x,H-y-h,w,h),$.NSZeroRect,2,1);}
const s=[['Today','today',10,0],['A  Stepped slab (today\'s, improved)','A',990,0],['B  One sheet, cut in two (recommended)','B',10,655],['C  Crooked paper','C',990,655]];
for(const [t,v,x,y] of s){text(t,x,y+8,26);pic('s5/tool-'+v+'-rest-960x600.png',x,y+48,960,600);}
text('Divider 1: a plate (recommended)',10,1325,26);text('Divider 2: the panes\' edges turn red',990,1325,26);
['rest','hover','drag','most'].forEach((k,i)=>['plate','lips'].forEach((g,j)=>{const x=10+j*980,y=1365+i*190;text({rest:'At rest',hover:'Hovered',drag:'Dragged',most:'Dragged, the pane at its tallest'}[k],x,y,18);pic('g-'+g+'-'+k+'.png',x,y+28,960,150);}));
$.NSGraphicsContext.restoreGraphicsState;
rep.representationUsingTypeProperties(4,$.NSDictionary.dictionary).writeToFileAtomically(T+'compare-all.png',true);