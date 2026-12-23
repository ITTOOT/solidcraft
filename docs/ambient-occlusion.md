# Ambient occlusion

Enable **Ambient occlusion** in the viewport's **View settings** menu or in
**Preferences → Graphics**. It adds soft contact shading at corners, recesses and
nearby opaque surfaces. It is on by default, with the key light's shadows below (it was off
before them; switch it off, or pick the Performance preset, for that look), applies immediately,
and is saved between runs. It also shades contacts with the viewport's virtual ground, independently
of the Ground shadow setting. Turning Ground shadow off leaves AO contacts enabled.
The shared **Graphics Preset** selector in both settings surfaces
combines AO with the display-quality and supersampling controls from #1319 and #1321:

| Preset | Ambient occlusion | Display quality | Supersampling |
|---|---|---|---|
| Performance | Off | Normal | Off (1×) |
| Quality | On | Fine | 2×, only while the view is still |
| Custom | Your manual combination | Your manual combination | Your manual combination |

Custom is derived from the current settings, not a third preset that overwrites them.
The defaults (ambient occlusion on, Normal, 1×) are no preset's mix, so the selector shows
Custom until a preset is picked. Individual controls remain editable. Selecting a preset
applies all three settings immediately; MSAA, realtime shadows, ground shadow, projection
and visual style stay unchanged.
Graphics preferences support Cancel, Apply and Restore page defaults. Adaptive supersampling
keeps #1321's 0.25-second settling delay, texture limit and 384 MiB memory cap;
the requested 2× may be reduced or skipped when the device cannot accommodate it.

The control channel and connected MCP clients can use the same command as the UI:

```json
{"command":"view.ambient_occlusion","params":{"enabled":true}}
```

`view.graphics_preset {"preset":"quality"}` (or `"performance"`) selects the preset.

`ui.prefs {"ambient_occlusion": true}` also sets the preference. The command changes
only display preferences, without adding a modelling undo step or moving the camera.

The GPU viewport uses 32 hemisphere samples per shaded pixel against an opaque depth
prepass (at most 2048 pixels on its longest side), the sample pattern turned by a
different angle at each pixel. One pattern for every pixel drew faint shifted copies of
nearby parts (#4167) and stepped bands along contacts (#3407); turned, they become a grain,
which a 4 × 4 blur by depth takes out: the term has its own texture, worked out once for each
pixel of the prepass (#9327). While the view moves (orbit, pan, zoom, resize), frames take 8
samples, and the full 32 follow once the view has held still for 0.25 s, the settling time
adaptive supersampling uses (#7165). `ui.screenshot` waits for that full-quality frame (at most half a second). The radius follows
model size, and depth-range rejection avoids shadows from distant foreground objects.
It supports orthographic and perspective cameras and respects section clipping.
Wireframe, transparent bodies, overlays and surface-analysis colours are unaffected.
Disabling it skips the depth prepass and sampling and releases the full-size depth map.

The ground follows the existing ellipse's visible-body bounds and up-axis convention,
slightly below their lowest point; it is not the origin grid or a saved floor object.
It appears only in shaded views from above. The receiver adds two triangles to the
existing depth prepass and draws contact opacity over the background, without another
texture or body-mesh copy. Its fragment sampling still adds GPU work, especially on
software adapters and with supersampling. The existing structured SSAO bands remain
a separate quality issue (#3407).

Live-preview bounds update the small receiver through frame metadata, without changing
the model scene's cache key or re-uploading unchanged model colours. Only its extent
grows to cover the preview; the existing ground height remains unchanged.

This is screen-space shading: off-screen and hidden surfaces cannot contribute.
The software fallback and CPU model snapshots do not apply this GPU effect. Capture
the actual window with `ui.screenshot` when reviewing it.

**Ambient occlusion darkness** and **Ambient occlusion reach** (Preferences → Graphics,
`ambient_occlusion_strength` and `ambient_occlusion_reach`) set how dark full occlusion is
(1 by default, so it shows beside the key light; it was 0.85 before it could be chosen) and how
far it reaches, as a share of the size of what the view draws (4% by default, as it always was).

## Shadows from a key light

**Shadows from a key light** (Preferences → Graphics, `realtime_shadows`, on by default) lights
the GPU viewport with a light fixed in the world, like the sun, and draws its shadows. Whatever
stands between the light and a face casts a soft shadow on it, and on the virtual ground while
the view's **Ground shadow** is on; the ground's soft patch then gives way to the bodies' own
shadows. **Light direction** and **Light height** (`light_azimuth`, degrees round the up axis
from X toward Y, 240 by default; `light_elevation`, degrees above the ground, 55 by default)
place the light; **Shadow darkness** (`shadow_strength`, the light's share, 0.5) and **Shadow
softness** (`shadow_softness`, 0.35) set its shadows. A face the light does not reach keeps the
rest of the light it had, so a shadow is never black. Safe graphics mode and Wireframe draw no
shadows. Switched off, the view is lit as before them: by the studio alone, with the ground
shadow's soft patch.

`ui.screenshot` captures the window itself. `ui.render`'s GPU picture takes the window's look,
its key light and its ground with it, so it shows the same shadows and occlusion.

How it is drawn: a depth-only pass draws every opaque triangle the view's scenes hold, those
the view culls too (their shadows can fall into the view), along the light into a 4096 × 4096
depth map (smaller where the device's textures are) fitted to the box of everything shown. The
map is drawn again only when what it holds changes: the scenes, a dragged component, the
section or the light; never for a new view, so orbiting costs no shadow pass. Each opaque
fragment then looks its point up in the map on a fixed disc of 16 taps, each filtered over
2 × 2 texels by a comparison sampler, so the edges are soft and hold still from frame to frame.
The point is first moved out along its normal and toward the light, by more where the light
grazes the face, so a face does not shadow itself. The depth-only pass, the comparison sampler
and the lookup (`textureSampleCompareLevel` on a 2D depth texture) all work on OpenGL.

What they cost (2026-12-17): on a VMware virtual GPU (SVGA3D, OpenGL backend), a 1600 × 892
window orbiting a 1.05 million triangle plant model in 102 draws at 1× took 21 to 26 ms a frame
with both off, and 22 to 25 ms with occlusion and shadows on; turning the light, so the map is
drawn again every frame, took 23 to 24 ms. The machine was busy and the frame rate held near
45 a second by the requests that drove it, so differences under about 2 ms are noise.

## Metal startup comparison (2026-10-15)

On an Apple M3 Pro (18-core GPU, 36 GiB unified memory), macOS 27.0
(26A428), both unchanged main `0872eb95` and this branch merged with that
revision reproduce the same startup defect: `solidcraft --sample` shows the
plate's edges and ground shadow but no opaque faces. AO is disabled on the
branch and does not exist on main. Both were built with `--profile ci`, launched
separately on Metal with MSAA 4x, and captured at 1200 × 850 logical pixels
(2400 × 1700 physical pixels). Their viewport captures are pixel-identical.
This establishes that the symptom also exists on main; this PR does not fix it.

For the AO comparison screenshots and timings below, the display mesh was
rebuilt by assigning the sample Plate opacity 0.99 and then restoring it to 1.0
(with the same colour, `#a6b0bd`). Measurements use opaque faces, GPU
tessellation and the actual native viewport after that rebuild. The screenshots
are attached in the review conversation, rather than committed as generated assets.

## AO-only rendering performance (2026-10-15)

These measurements predate the combined presets. They isolate AO at Normal
tessellation with supersampling off; they are **not** timings for the combined
Quality preset, which also requests Fine tessellation and adaptive 2× supersampling.

Same M3 Pro / macOS machine and `ci` build profile as above (not a release-build
claim). Window: 2400 × 1700 physical pixels; model viewport: 1900 × 1312.
Orthographic home view, shaded with edges, MSAA 4x, normal display quality,
supersampling off, ground shadow on, grid/origin/sketches hidden. The heavier
design is a rectangular body pattern of the sample: 5 × 5 plates, X spacing
90 mm, Y spacing 60 mm, fitted to the viewport (25 opaque bodies).

These are **completed render-work milliseconds per frame**, not the UI-only
`ui.inspect.frame_ms` or a claimed display FPS. Temporary native instrumentation
measured from the beginning of `paint_and_update_textures` through command
submission and `device.poll(PollType::wait_indefinitely())`. The renderer's
accumulated surface-acquisition/queue-submit timing was subtracted; presentation
and UI layout are excluded. This includes CPU render preparation and waiting
for GPU completion. Continuous repaint was enabled. Instrumentation was removed
from the source after building the measurement binary.

Each design ran three alternating Performance/Quality pairs: 2 seconds warm-up
after each switch, then 3 seconds recorded. No builds ran during measurement.
The table pools the recorded frames; p95 exposes variability on this shared
desktop. It is a local comparative measurement, not a hardware-independent FPS
guarantee or a modelling/recompute benchmark.

| Design | Preset | Frames | Median render ms | p95 render ms |
|---|---|---:|---:|---:|
| sample | performance | 1082 | 2.52 | 2.65 |
| sample | quality | 1077 | 6.35 | 7.27 |
| 25-plates | performance | 1074 | 3.15 | 3.45 |
| 25-plates | quality | 1082 | 6.93 | 7.50 |

Per-trial medians (ms), in chronological order:

- sample-performance: 2.53, 2.47, 2.53.
- sample-quality: 5.82, 4.48, 7.08.
- 25-plates-performance: 3.13, 3.16, 3.14.
- 25-plates-quality: 6.80, 7.02, 6.95.

## AO while the view moves (2026-10-26, #7165)

Apple M4 Max, macOS 27, release build, MSAA 4x, ground shadow on, normal display quality,
supersampling off. The design is `solidcraft-cli bench-agent --save` (1,280 bodies, 767,476
triangles), fitted to a 1600 x 960 point viewport. The camera was turned through `ui.camera`
every 8 ms for 6 seconds while a Metal System Trace recorded the window. The figure is the
median fragment time of the command buffers that drew the scene (over 1 ms of GPU work), one
trace per configuration, three interleaved series.

| | Series 1 | Series 2 | Series 3 |
|---|---:|---:|---:|
| AO off | 3.79 ms | 4.16 ms | 3.82 ms |
| AO on, 32 samples while moving (before) | 4.48 ms | 5.41 ms | 4.70 ms |
| AO on, 8 samples while moving | 3.96 ms | 3.80 ms | 4.17 ms |

AO added about 0.9 ms of fragment time to each moving frame before, and adds about 0.06 ms
now. The still frame and its cost are unchanged. This is one machine and one design; the
ratio, not the milliseconds, is what carries over to slower GPUs.
