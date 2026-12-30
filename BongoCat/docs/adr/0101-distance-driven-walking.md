# ADR-0101: Drive the walking pose from window travel

## Status

Implemented in the Windows desktop pet development build, 2026-12-28.

## Context

The Windows overlay knows the monitor bounds, DPI and actual viewport. The runtime owns animation.
The supplied Mutsumi export has no walking clip. Its legs share an ArtMesh with two disconnected
sets of triangles. A free-running loop would drift as the window eases into a stop.

## Decision

The window owner sends the active model generation, signed trip length in canvas widths and
eased fraction travelled through a single latest-value slot. This uses the same progress as
the window origin before pixel rounding. Finishing or cancelling clears the slot. Reliable
commands and input edges never wait behind walk updates.

The Windows owner samples one delay from 15 to 45 seconds on placement and after each stop.
The deadline uses the session clock and stays fixed across frame ticks. Dragging, resizing or
moving to a different display starts a fresh wait. A manual trip bypasses the deadline.

Each autonomous trip draws its direction once, including the first trip after
placement. Left and right are equally likely outside the 40 DIP edge margin. Inside that
margin the pet walks inward. Consecutive trips can go in the same direction.
The shared tray and pet menu can also request a single 180 DIP trip to the right. The next
tick starts from the live window position and clips the destination to the work area.
At the right edge the request ends without moving. The command leaves the automatic
walking preference untouched. Dragging, hiding and switching models cancel either trip.

The runtime ignores stale generations and binds the rig during model preparation. The Live2D
adapter resolves validated drawable names to source IDs. The rig checks the canvas, named
meshes and leg separation. Unmatched models retain their normal animation. The runtime fits
whole step pairs to the distance, converts screen direction to model space, blends the gaze
before physics and adjusts fresh vertices before snapshot publication. No mesh edits accumulate.

For the matching export the runtime looks for the original `mutsumi-turnaround.png` beside
the executable. Debug builds also check the development workspace's `assets/live2d/mutsumi`.
The size and FNV-1a checksum identify the exact UV layout. Missing or changed art and trips
shorter than 0.065 canvas widths retain the front-facing step. The sheet is a private
companion asset and is not bundled into the application.

During preparation the runtime adds one texture and five fixed meshes to the generation.
The profile uses the left-facing silhouette, mirrored for rightward travel. The hair clip
therefore appears in both directions. The two legs share the shoe outline and move independently.
Each stance locks a foot in world space while the other passes it. The first and last swings
cover half steps. The knee bends towards the toe and the near arm opposes the near leg.
The original model continues evaluating behind the profile. Its expressions and blink become
visible again on the return turn. Renderer topology stays fixed even across skipped frames.

On return to rest the runtime marks the original vertices dirty. D3D11 refreshes vertices after
a frame gap because the channel may have coalesced the frame carrying the change flags.

### Daydreaming

The Windows pet window measures 30 seconds of uninterrupted availability on the session
clock. Left and right presses, moving or sizing the pet, a manual walk, hiding and replacing
the window reset the wait. Automatic travel and global input leave it running. The timer
rearms after the five-second pose even when automatic walking is off. The first idle tick
chooses desk or guitar with equal probability. The window retains that choice until wake
or cancellation, including when the render consumer skips frames.

The runtime publishes daydream support only on a successful model commit. An elapsed
sample for the matching generation takes priority over the trip in the latest-value slot.
Daydreaming preserves a pending departure. If it comes due during the pose, the first awake
tick starts the trip. If the pose interrupts an active trip, the window cancels that route
and samples a fresh delay from the moment it stopped.
Other models keep walking. The supplied desk reference peaks at frames 29, 70 and 111 at
30 fps. The runtime uses those timings to rotate the original model's head, hair and flower
together. Hands stay on the desk. The desk, flower and “saki” thought bubble use fixed meshes
coloured from an opaque texel in the supplied face atlas. The bubble appears as the pet
settles. Only the lettering is counter-reflected when the model is mirrored.
No recording or media decoder ships with the app.

The silent guitar pose keeps the original face, uniform and limbs. The instrument uses
fixed meshes based on the [Schecter AC-EX-7-AveMujica/Mortis/SIG](https://schecter.co.jp/collaboration/4432/?products=ac-ex-7-avemujica/mortis/sig#detail)
with a pink glitter finish, seven strings and a maple fingerboard. Both hands follow
targets in instrument coordinates. Only the original cuff and finger triangles pass
in front of the neck, leaving the sleeve behind it. The pose uses no additional skin
or external texture.

## Verification

Runtime tests cover foot contact, direction, mirror, generation changes and an unaffected
preset. Windows tests cover timing and capture cancellation. With the private model in the
sibling `model/Mutsumi` directory and the original turnaround sheet available, run
`cargo test --locked -p bongocat-overlay --lib mutsumi_walk -- --ignored` to check shoe positions
and the visible iris in offscreen D3D11 frames. The tests also cover skipped frames, stopping and restarting a
trip at 80% scale, mirrored walking and committing a replacement model during a step.
