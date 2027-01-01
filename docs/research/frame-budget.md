# Staying smooth under load: what games, browsers and toolkits do

Research for [#1825](https://github.com/HugeLetters/phantom/issues/1825) and [#1904](https://github.com/HugeLetters/phantom/issues/1904), 1 January 2027. Nothing was built or measured for it. Phantom's figures come from earlier measurements on a busy M3; "Rune" is revision [`c136049a5`](https://github.com/anomalyco/rune/tree/c136049a5c497a4d310222edb371b208baa542b8), the one PR #1900 moves to. Every link was read at its source, in whole or the part used.

## What to do

**Do prioritized steps beat slowing endless motion? No, not as the next thing to build.** Slow the endless motion first, and keep the priorities as an order.

- The chip's time for a frame is known only afterwards, so every game I found goes by earlier frames. Only work on the processor is fitted into what's left of the current one.
- A new picture of the water costs more than everything else in its frame (8.1 → 17.4 ms in a small window). From 20 pictures a second to 2.5 drops seven of eight of them, and each one drawn looks the same as before.
- In a large window most of an opening's frames are late with no picture at all (20.8 ms). That is the dialog and the list, which can't be skipped. They have to get cheaper: #1904, #1835, #1433.
- Every cheaper version is one more look to draw and approve, and switching between two can be seen.

In this order:

| | What | Size | Why here |
| --- | --- | --- | --- |
| 1 | **Finish slowing endless motion by late frames** (branch `by-load`), and wait longer before each new try that fails | Built; the wait about 10 lines | The largest cost, and the look stays |
| 2 | **A movement starts when its first frame is shown,** not when it was asked for | 20 to 40 lines in the kit | Slow first frames swallow short openings today |
| 3 | **Prepare shaders and effects before first use** | About 20 lines; count first what is prepared late | Two calls Rune already has |
| 4 | **Judge by milliseconds late per second,** not frames a second | Small, part of #1904's check | It says whether 1 to 3 worked |
| 5 | **Move things by when a frame will be shown** | Measure first; then about 30 lines, or a request to Rune | A real fault, its size unknown |
| 6 | **Draw one costly soft layer with fewer pixels,** if 1 to 5 aren't enough | Medium for each layer; the user approves the look | The waves, or the glow |

**Not worth it:** scaling the whole window, switching quality automatically, a steady 30, fixed steps with blending, a scheduler or idle queue, rebuilding pictures from earlier frames. Reasons are below.

## Quality by budget

**Dynamic resolution.** The game draws its 3D scene with fewer pixels when the chip's recent frames took too long. The interface stays sharp.

- *Evidence:* common in shipped games. Unreal [steers by earlier frames' chip time](https://dev.epicgames.com/documentation/en-us/unreal-engine/dynamic-resolution-in-unreal-engine), keeps headroom, ignores small increases and drops at once after several frames over budget, since it "can't actually predict" a sudden effect. Console games [leave the interface at full resolution](https://martinfullerblog.wordpress.com/2023/10/11/dynamic-resolution-scaling-drs-implementation-best-practice/). On a PC, [other programs and changing chip speeds upset the timing](https://martinfullerblog.wordpress.com/2025/01/06/dynamic-resolution-scaling-on-pc/).
- *Fits:* the control loop does, the scaling doesn't. Phantom is mostly text and sharp edges, and games hide the change with motion and temporal smoothing that Phantom lacks.

**Down at once, up slowly.** Different rules for giving way and coming back stop a picture from swinging between two states.

- *Evidence:* Android's library [looks at 2 seconds](https://android.googlesource.com/platform/frameworks/opt/gamesdk/+/refs/heads/main/games-frame-pacing/common/SwappyCommon.h), slows when over 10% of frames were missed, and [speeds up only when none was and the work fits](https://android.googlesource.com/platform/frameworks/opt/gamesdk/+/refs/heads/main/games-frame-pacing/common/SwappyCommon.cpp).
- *Fits:* `by-load` halves the pictures after one late frame and doubles them after 2 quiet seconds. Reacting to one frame is fine, as a mistake only makes the water coarser for a moment. But it can't know whether the faster rate fits, so in a long scroll it may try, miss and fall back every 2 seconds. One missed refresh in 2 seconds is 8 ms late per second, which Apple calls noticeable. Doubling the wait after each failed try (2, 4, 8, up to 30 s) fixes that.
- *Lateness or chip time?* Keep lateness. It's what a person sees, and it includes other apps.

**Costly layers with fewer pixels.** Smoke, fog and glow are drawn small and enlarged.

- *Evidence:* NVIDIA's sample went [from 25 to 51 frames a second](https://developer.nvidia.com/gpugems/gpugems3/part-iv-image-effects/chapter-23-high-speed-screen-particles) at a quarter of the width and height, with extra work against blocky edges. Halo: Reach drew soft effects at half size and [Destiny at a quarter](https://advances.realtimerendering.com/s2013/Tatarchuk-Destiny-SIGGRAPH2013.pdf).
- *Fits:* for soft things only, never stars or edges. Rune can't draw an element at half size, but Persona 3's `helper` (`scenery.rs`) already works out slow-changing parts once per 16 × 16 pixels. The waves (3.4 of 9.2 ms) are the candidate. Warning: a half-size ground was no cheaper in Jose's Shop.

## Frame pacing

**Time by when a frame is shown.** A frame that starts late but is shown on time should draw things where they belong at showing time. Otherwise motion stutters with no frame missed.

- *Evidence:* Croteam's Alen Ladavac [traced exactly this "heartbeat"](https://medium.com/@alen.ladavac/the-elusive-frame-timing-168f899aec92) in The Talos Principle. Apple says to [animate by the target presentation time](https://developer.apple.com/documentation/quartzcore/cametaldisplaylink/update/targetpresentationtimestamp).
- *Fits:* **Phantom has the fault.** Rune's own animations use the target time, but the clock it gives an app (`Tx::clock`, in `rune-runtime/src/runtime/frame/step.rs`) is the processor's time as the frame begins. All the kit's springs (`Glide`, `Ui::moves`) and `Ui::clock` go by it.
- *First* log how much "begun" to "due to be shown" varies during an opening; `by-load` already receives both. Under 1 ms, leave it. Otherwise round to the screen's next refresh, or ask Rune for the target time.

**After a hitch.** Motion under way catches up; motion that begins on the slow frame starts once that frame is shown.

- *Evidence:* Rune does this for its own animations, and says Core Animation does (`rune-host/src/frame/clock.rs`).
- *Fits:* **the kit doesn't.** A `Glide` starts counting when its target changes. If that frame takes 50 ms, the next one moves it 50 ms on. Jose's dialog starts its clock the same way, while Persona 3's opening already waits a frame. This is probably part of #1904's "the movement is never seen". Count at most one refresh for the first step, with a test on the virtual clock.

**Fixed steps with blending.** [Physics advances in equal steps](https://gafferongames.com/post/fix_your_timestep/), and the drawing blends the last two. *Not needed:* `Glide` already works in small steps and ends exactly at the current time.

**Steady 30 or uneven 45.** An even slower rate beats a faster one that jumps.

- *Evidence:* [33 players](https://web.cs.wpi.edu/~claypool/papers/frame-variation-chi-23/paper.pdf) rated play by its slow frames more than by its average. [A later study of over 130](https://web.cs.wpi.edu/~claypool/papers/frame-variation-mmsys-24/paper.pdf) found that how long an interruption lasts matters, not how often. Both studied games. Apple [advises 30 on a fixed 60 Hz screen](https://developer.apple.com/videos/play/wwdc2021/10147/) when 60 can't be held, and the highest even rate on an adaptive one.
- *Fits:* as a measure, not a mode. An opening is over before a controller could settle on 30.

## Spreading work over frames

**Budgets and update rates.** Each system gets a share of the time, and less important things update less often.

- *Evidence:* Destiny shipped with [processor budgets for each part of rendering](https://advances.realtimerendering.com/destiny/i3d_2015/I3D_Tatarchuk_keynote_2015_for_web.pdf). Unreal's [animation budget](https://dev.epicgames.com/documentation/en-us/unreal-engine/animation-budget-allocator-in-unreal-engine) lowers update rates by importance; its [significance manager](https://dev.epicgames.com/documentation/en-us/unreal-engine/significance-manager-in-unreal-engine) only ranks. Indiana Jones [spreads updates over frames](https://enginearchitecture.org/downloads/REAC_2025_Indy.pdf) and accepts the delay.
- *Fits:* the idea is `Ui::turning`, where the background has its own rate. A manager is for hundreds of competing objects. `by-load`'s one number and named order is enough.

**Reusing earlier frames.** Keep what hasn't changed, or build a sharp picture out of several rough ones.

- *Evidence:* Firefox cut power use [by three times or more in many cases](https://mozillagfx.wordpress.com/2019/10/22/dramatically-reduced-power-usage-in-firefox-70-on-macos-with-core-animation/) by sending only what changed to the screen.
- *Fits:* keeping pictures does, and PR #1900 makes room for it (96 MiB). Building from rough frames doesn't: it smears text and thin lines.

## User interfaces

**A compositor.** Browsers move finished layers [on a thread of their own](https://developer.chrome.com/docs/chromium/renderingng-architecture), so slow page code can't stop scrolling.

- *Evidence:* Chrome on Android now updates pages at 60 while scrolling at 120; [its field trial](https://github.com/chromium/chromium/commit/1f5c459f0473) found better power, delay and memory.
- *Fits:* it's Rune's job. What Phantom can do is build no view for what only moves (#1837).

**Idle work.** Browsers run optional work [in the gaps, 50 ms at most](https://w3c.github.io/requestidlecallback/). *Not needed:* heavy work is in the service, and nothing in the window waits for a gap.

**Counting hitches.** Apple adds up how late frames were, per second of movement.

- *Evidence:* [under 5 ms per second is good, 5 to 10 noticeable, over 10 distracting](https://developer.apple.com/videos/play/wwdc2020/10077/). Xcode's [newer scale](https://developer.apple.com/documentation/xcode/understanding-hitches-in-your-app) is milder: good up to 10.
- *Fits:* yes, from the two hooks `by-load` uses. It needs a real window, so #1904's instruction counts stay the automatic check.

**What others dropped.** Chrome [removed its low-resolution stand-in tiles](https://github.com/chromium/chromium/commit/6d5cc6d063310024b9fe06a52d9f45264b2e3a3e) once nothing used them. Flutter gave up recorded shader warm-ups (next part).

## First use

**Shaders prepared early.** The chip's programs are compiled before they're needed, in the background.

- *Evidence:* late compiling can take [100 ms or more](https://dev.epicgames.com/documentation/en-us/unreal-engine/avoiding-runtime-shader-compilation-in-unreal-engine). Apple says to [build all known ones up front](https://developer.apple.com/library/archive/documentation/3DDrawing/Conceptual/MTLBestPracticesGuide/Pipelines.html). Flutter's warm-ups by recorded use [were hard to make and went stale](https://github.com/flutter/flutter/blob/main/docs/engine/impeller/docs/faq.md); its new renderer has a small fixed set.
- *Fits:* yes, as Phantom's set is small and fixed. Rune compiles an app's shader in the background and draws the element without it meanwhile, so the risk is a flash, not a stall. Blur, glass and isolated layers can stall. `App::prewarm_shaders` and `App::prewarm_effects` cover both, and Phantom calls neither. Name only the current style's, and prepare another's when it's chosen. Rune reports each compile (`PipelineBuildEvent`): count them in a first opening before and after.

## Power

**Rest when nobody looks.** Decoration stops when hidden, and slows or goes on battery.

- *Evidence:* Apple: [halt work that isn't visible](https://developer.apple.com/library/archive/documentation/Performance/Conceptual/power_efficiency_guidelines_osx/WorkWhenVisible.html). Chrome drew [20% fewer frames](https://blog.chromium.org/2021/12/chrome-windows-performance-improvements-native-window-occlusion.html) once covered windows rested. Windows turns [its frosted glass plain](https://learn.microsoft.com/en-us/windows/apps/design/style/acrylic) in battery saver and on slow machines.
- *Fits:* done. Endless motion stops in a hidden window, behind another app, under Reduce Motion and, by default, on battery. Rune also slows down on a hot Mac. Nothing to add.

## Not proven

- How often Phantom stutters from the clock (5), or stalls on a first use (3).
- That doubling the wait helps: it's worked out from the rule, not measured.
- How much is late on a quiet Mac. The figures here come from a busy one.