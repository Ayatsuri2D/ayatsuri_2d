# Changelog

## Unreleased
### Added
- **Physics on a bone chain.** Pick the bones of one chain in the Bones
  tool and press Add physics. Each bone gets a parameter that turns it
  by up to 30 degrees either way, and a new physics group gets one
  pendulum stage per bone, as long as the bone, listening to the head
  and body angle parameters the model has. Everything made is ordinary
  parameters and physics, so it exports to moc3 and runs in the SDK like
  any other. A chain with IK on it is refused, since the IK would hold
  it still. With Up and down too ticked, a second group answers the
  head going up and down through two parameters for the whole chain:
  one curls it, the tip the most, and one stretches and squashes it.
- **cmo3 export for Cubism 5.2.** The cmo3 tab of Export has a For
  choice: Cubism 5.3 and later (the default), or Cubism 5.2. A model
  with a 5.3 blend mode targets Cubism 5.3, which 5.2 does not know: it
  opened such a project as SDK 3.0, dropping inverted masks, colours and
  blend shapes and scrambling the layers. Written for 5.2, the project
  keeps the 5.0 target and those meshes take the closest older blend
  mode, listed in the log.

### Fixed
- **Several bones picked from the palette.** Ctrl+click and Shift+click
  on bone rows in the Deformer and Bones palettes left out every bone
  inside another picked bone, so a bone and its child, or the bones of a
  hand, could only be picked together on the canvas. Bone rows now pick
  down a chain the way the canvas does.
- **Extended interpolation to and from Cubism projects.** A parameter set
  to Ellipse or SNS interpolation in Cubism Editor came into Ayatsuri as
  plain straight-line keys, and one set in Ayatsuri went out to a .cmo3 as
  a row of extra keys with the setting lost. A project now keeps it both
  ways: the object keeps its own keys, and the method, the number of
  points and the scale are read and written the way Cubism Editor stores
  them. This covers a warp deformer or art mesh keyed on that one
  parameter; an object on several parameters, or with blend shapes, still
  goes out with the keys along its curve.
- **Ellipse interpolation follows Cubism's orbit.** Ellipse drew a
  parabola through the keys, which sat a few pixels off what Cubism
  Editor draws for the same keys. It now takes Cubism's ellipse, measured
  on its projects: each key value is read as an angle in degrees round
  the orbit, so keys at -30, 0 and 30 give the arc of a 60 degree turn,
  and Scale multiplies that angle. Models with Ellipse interpolation on a
  wide parameter range move slightly differently between keys than
  before; on a small range (0 to 1) the curve is unchanged.
- **A mesh weighted down a long bone chain in Cubism.** Exported to moc3
  or cmo3, a mesh weighted to a chain of bones took a keyform for every
  combination of its bones' keys, three times as many for each bone: a
  tail on six swinging bones came to 2673 keyforms and a 31 MB project
  that Cubism Editor crawled through. Past 64 keyforms such a mesh now
  goes under one warp deformer per bone, each inside the one before and
  keyed on its own bone alone, so the keyforms add up: the same tail is
  one mesh keyform and a 3 MB project. A point weighted to one bone
  lands where it did; where bones blend, and when the whole chain curls
  hard at once, the shape comes close and not exact, and the export log
  gives the distance. Shorter chains keep their exact mesh keyforms.
- **Glue in Cubism projects.** Opening a .cmo3 dropped its glue, so a
  mesh that relies on glue showed its raw keyforms: a face glued to its
  blush and line folded in on itself at head turns. Glue now comes in
  with the project, and goes back out when you export a .cmo3.
- **Missing meshes in an exported Cubism project.** A mirrored mesh, or
  one with a few folded triangles, came out with back-face culling on, so
  Cubism Editor hid it or cut holes in it (an eye gone, a slanted block
  across the face). Those meshes now go out double-sided, as they show
  here.
- **A .cmo3 export keeps the Cubism project it came from.** A model
  opened from a .cmo3 is exported onto that project: with nothing changed
  the file comes out as it went in, and after an edit to keyforms,
  opacity, draw order, colours, parameter ranges or names only those
  values change. Layers, edit points, UVs and the rest of the Cubism
  Editor data stay. A change to the structure (meshes, keys, parents,
  parts) still writes the project from the model, and the log says why.
- **Cubism 5.2 project details.** Glue is listed under a part and the
  root deformer carries the ID Cubism expects, which the Editor had to
  repair on load before; the "Cubism 5.2" choice stamps a 5.2.0 file
  version.
- **The Parts palette of a Cubism project.** A .cmo3 comes in with every
  folder it has: folders of one name stay apart, empty folders stay, and
  each keeps its ID. Locks, hidden objects, parameter descriptions, 2D
  parameter pads, glue with no points yet and the folder each glue sits
  in go back out in a .cmo3 export, also after the source project is
  gone.
- **Start-up on a second graphics card.** When the window cannot be made
  on Vulkan, the app starts once more on OpenGL.
- **IDs in Cubism projects.** Cubism Editor refuses an ID with a space,
  a symbol or a letter outside ASCII (`X1 Hair`, `R_Eye_60°`) and renames
  it on load, where two renames can clash and keyforms end up on the
  wrong parameter: a warped face. Exported IDs now use letters, digits
  and `_` only and never repeat; the old ID stays as the name.
- **A parameter in two folders** is written in the first one only, as
  Cubism Editor expects.
- **Art sliding inside meshes in Cubism projects.** A mesh's base points
  were written at its default pose. Cubism reads the art through those
  points, so on a rig whose default pose bends its meshes (any model
  brought in from a .moc3, or a default key that was edited) the art slid
  inside the mesh: smeared faces, doubled lines. The points now sit on
  the art, and the keyforms alone place the mesh.
- **Blend shape weight limits in Cubism projects** were dropped both ways;
  they are now written and read, with the class line Cubism Editor needs
  to load them: without it the Editor opened the project with no limits,
  so every blend shape applied in full.
- **Rotation deformer base angles** were read as zero from a .cmo3, which
  moved every mesh under such a deformer.
- **A mesh resting wholly off the canvas** lost its art in a Cubism
  project, and the project could not be opened again here.
- **Blend shapes in Cubism projects.** Exporting a .cmo3 dropped every
  blend shape, and opening one left them out too. Blend shape parameters,
  and the blend shapes on art meshes, warp and rotation deformers, now go
  out and come back in.

## 0.6.6 (2026-12-21)
### Added
- **New IK, Spine style.** Pick the bones of one chain (any order) and
  Add IK: a target bone is made at the last bone's tip, at the top
  level, named after it, and picked, so dragging it moves the arm.
  Picking a target bone last still reaches for that one.
- **Softness, Stretch and Compress** on IK, in the Inspector. Softness
  (px) eases a chain of two bones or more into full reach so the elbow
  does not snap straight. Stretch lengthens the chain past full reach so
  its tip stays on the target; Compress shrinks a single bone when the
  target is nearer than its tip. A stretching or compressing chain
  exports to moc3 and cmo3 as warps: exact at the baked keys, close
  between them.
- **Lock joints** (Tool Details, Bone tool, on by default): the arrow no
  longer slides a bone's joint off its parent bone; dragging the joint
  turns the bone instead. Root bones still move.
- **Tool Details lists picked meshes and bones as a count** (Bone tool):
  click it for the full list.

### Fixed
- **Copy Form and Paste Form shortcuts.** Ctrl+Shift+C and Ctrl+Shift+V
  (and Ctrl+Alt+C, Copy IDs) did nothing; they work again outside text
  fields.
- **Picking a deformer after a mesh.** One click on a deformer row now
  takes over from a selected art mesh, without a click on empty canvas
  first.

## 0.6.5 (2026-12-18)
### Added

- **Bone workflows** (Settings > Experimental > Bones):
  - **Auto IK.** Tick Auto IK in Tool Details (Bone tool) and drag a
    bone by its tip with the arrow: the bones above it bend so the tip
    follows the pointer (a hand pulls the elbow and shoulder along), in
    the keyform the parameters sit on, as one undo step. The chain goes up
    to a bone marked Chain root in the Inspector, or as many bones as
    Chain length says. Ctrl still turns the bone alone.
  - **IK over any number of bones.** Add IK now takes a chain of three
    bones or more too, bent from its keyed pose until its last bone's tip
    reaches the target. A bone's new Target in the Inspector makes (or
    remakes) the IK from that bone up its chain in one pick, so a foot
    stays planted through a squat or a walk cycle; its keys, mix and bend
    stay when the target changes. One and two bone IK work as before.
  - **Pins.** A click with the Bone tool where there is no bone makes a
    pin there: a bone of no length, drawn as a dot in a ring, under the
    selected bone. Auto weights leans each point on a pin by its distance
    to it, and dragging a pin moves it (keyed like a bone's move), so a
    cheek or a cloth fold can be pushed around by a point.
  - **Bone switches** (vitruvian bones): several sets of bones for one
    limb, a straight arm and a bent one, under one parent. Pick the first
    bone of each set and Make switch: a new parameter picks the set,
    stepped, so it can be keyed, and Tool Details or the Inspector shows a
    button per set. Art weighted to one set follows the same bones of the
    set that is on, from the pose it was bound in; the sets that are off
    are hidden on the canvas.
  All of them export to moc3 and cmo3: long IK chains as solved turns
  like short ones, pins as any bone, and a bone switch as keyforms of its
  weighted meshes on the switch parameter, with the step kept close.

- **Indonesian.** The interface is now also in Bahasa Indonesia
  (Settings > General > Language; a system set to Indonesian picks it).
  Translated with tools, so corrections are welcome.
- **Deform Brush types and shapes (#86).** Tool Details now picks one of
  three brushes: Deform pushes points along the stroke as before,
  Expansion swells what is under the brush while the button is held
  (Shift shrinks it), and Warp shaping evens out a selected warp
  deformer's division points, which untangles collapsed ones (the corners
  stay put). Each type keeps its own size, strength, hardness, shape and
  angle. Brushes can be a circle, a square or a thin line, turned by
  Angle; the cursor shows the shape. C + drag turns the brush and V +
  drag sets its hardness, as B + drag sizes it (a tap on V still lays a
  guide). Brush Selection gets the same shapes and angle. Edits land in
  the current keyform, one undo step per stroke, and a brush selection
  still limits which points move.
- **Parameter controllers.** In the Animation workspace the new Parameter
  Controller tool puts handles on the model that move many parameters at
  once. Its Tool Details pick the mode: Add single-point controller puts
  one on the frontmost art mesh under a click, Add direction controller
  takes a drag (start to end). The tool starts in Add single-point while
  a scene has no controllers yet, and a click in Select mode, or with no
  scene open, says what to do instead of doing nothing. A new
  controller starts with the parameters of the nearest keyed deformer
  above its mesh (it started with none when the mesh sat in an unkeyed
  warp), and dragging one whose parameters physics drives says so: with
  Physics on they are written over every frame. Pick a controller's
  parameters in Properties (the meshes they move light up), then drag
  it with the selection tool: its parameters are solved so it follows the
  cursor and are keyed at the playhead, one undo step per drag. Give it a
  target (Tool Details > Edit target, or the Inspector) and with Follow
  target on (Animation > Parameter Controller, or the button under the
  view) it follows that controller every frame without keys: a point
  goes to a point or onto a direction's line, a direction turns the short
  way toward a point or lines up with another direction, with Extend
  Direction Controller to use the whole line. Each controller has a
  keyable Weight (0 to 100) on the Timeline under Parameter Controller.
  Controllers sharing parameters are solved together in calculation
  units, set in Calculation unit settings (order, Valid, hints when a
  later unit overwrites or a target is solved after its follower,
  Automatic ordering). Also: selection lock, display settings, flip and
  convert between direction and single-point controllers, copy and paste
  between scenes, Calculate collectively before playback, image and video
  export with the following, Animation > Track > Animation baking of
  parameter controllers (keys the following and removes the controllers,
  optionally keeping the scene as `<scene>_COPY`), and export or import
  of a track's controllers as `.paramctrl3.json`, in the same layout the
  Cubism Editor writes, so files open in either app. Controllers put
  themselves back after the model changes; ones whose mesh is gone show
  grayed.
- **Physics presets of your own.** The Preset boxes in Physics Settings
  now work. Under Input settings, Add… keeps a group's inputs and their
  normalization under a name; under Physics model settings it keeps the
  pendulum (each node's place, mobility, delay, acceleration and radius).
  Picking one in Name puts it on the group open now, on any model; if
  the group holds settings no preset keeps, it asks before replacing
  them. Overwrite Save, Rename… and Delete change the picked one. Head,
  Torso and Chest input stay as built-in input presets. Presets are kept
  in `physics-presets.json` in the config folder.
- **Keys on several parameters at once** (#84). Ctrl or Shift click
  parameters in the Parameters palette, then the key buttons (••+, •••+,
  •+, •−, unbind), the Modeling menu and their shortcuts work on all of
  them, each at its own min, default, max or current value, as one undo
  step.
- **Animation templates.** Select keys on the Timeline, right-click one
  and choose Save keys as template… to keep them under a name. The new
  Templates palette (beside the Timeline in the Animation workspace, or
  Window > Templates) has a button for each: one click puts its keys at
  the playhead, on the rows with the same parameter and part ids, so a
  blink made once plays on every model, ready for a GIF emote. Keys for
  ids the model lacks are left out, and each insert is one undo step.
  Templates are JSON files in the config folder's `anim-templates`, so
  they can be shared by copying them; subfolders show as groups, and the
  save dialog takes a folder to save into. A saved Animation layout gets
  the palette beside the Timeline once. The palette has Refresh and Open
  folder, and right-click on a template deletes it (#69).
- **Mirror Edit reaches the other side's object.** With Mirror Edit on,
  editing a key of a mesh or warp that sits on one side of the axis (a
  left eye) now moves its twin on the other side (the right eye) the
  mirrored way, in the twin's key at the same parameter values, as one
  undo step. The twin is the object of the same kind and point count
  whose points sit where this one's would mirror, and it must be keyed on
  the same parameters. An object across the axis still mirrors onto
  itself, as before (#70).
- **Only the bones being worked on show (#89).** Bones of objects on
  top of each other no longer pile up. With bones picked, only their
  chains show; with a mesh selected, only its bones (their weights, the
  bone it hangs from, its `<mesh>_bones` folder); Weight Paint shows the
  bones of the mesh it paints. With nothing selected the arrow shows the
  bones of the mesh under the pointer and the Bone tool shows them all.
  While bones are picked the other bones dim (still clickable) and the
  picked ones draw on top. Esc lets go of the picked bones. Tick Show all bones in Tool Details
  (Bone and Weight Paint) to see every bone anyway.

- **Folds are remembered (#90).** Folded deformers and parts, and closed
  parameter and bone folders, come back folded the next time the model
  opens. They are kept per file in the app (`fold-state.json` in the
  config folder), not in the model, so a model you share opens
  unfolded for others.

### Fixed

- **Mirror Edit did nothing with the Deform Brush or Deform Path.** With
  Mirror Edit on, the Deform Brush now has a mirrored twin across the
  axis that pushes, expands and shapes the mirrored way, live as you
  brush, and a brushed object on one side moves its twin on the other
  when you let go. Bending a mesh with its deform path mirrors the same
  way.
- **Mirror Edit lost track of a mesh's points in a bent key.** Dragging
  points of a mesh that spans the axis (a face) mirrored only while the
  mesh was still symmetric, since partners were found where the points
  are drawn now. They are now paired on the mesh's rest shape, so the
  other side follows in any key, and it moves live as you drag (the
  other side of the mesh, or the object across the axis), not only when
  you let go.
- **Moving a deformer into another scrambled the tree (#91).** Moving a
  deformer under one further down the list re-sorts the list, and the
  names you gave deformers, and their eyes, stayed where they were in
  the list, so they landed on other deformers (a `[HAIR]` folder seemed
  to vanish with another name in its place). They now go with their
  deformers. Moving several picked deformers at once also put some
  under the wrong parent; each move now finds them by ID.
- **Closing from the taskbar skipped Unsaved Changes.** With the window
  minimized or behind another app, closing it quit at once and the work
  was lost; it now comes back to the front and asks first.
- **Bones moved only one mesh.** Auto weights bound just the last mesh
  picked; it now binds every selected mesh to the picked bones in one
  undo step.
- The Deform Brush keeps to the Brush Selection (#87): with points
  painted on an object, only those move, each as much as its weight.
- **Undo in the Edit menu skipped Timeline key edits.** Ctrl+Z took them
  back only in the Animation workspace, and the menu never did. Both now
  undo key edits first wherever the Timeline or Templates palette is
  open.
- **B did nothing with the Deform Brush or Glue tool in hand** (#85).
  B + drag still sizes the brush; a tap of B now picks Brush selection.
- **Inherited clipping could paint white over the face in the export**
  (#83, thanks KNN-07). The hidden mask helpers copied their source's
  blend-shape opacities, so a tracked parameter could fade a helper in.
  Their blend shapes now keep them at zero opacity.
- **Delete glue on the yellow Glue tag did nothing** (#82). The tag's
  right-click item only selected the glue; it now deletes it, as one undo
  step.
- **Paste Form mirrored turned the art over.** It pasted the copied key
  and then flipped it, so a warp's columns came out reversed and the art
  inside was mirrored, the same as Flip. The copied shape is now mirrored
  and set where the key's shape is, each point taking the copied point
  that mirrors onto it, so a left eye's key pastes onto the right eye
  with its art the right way round.
- **Hiding a mesh inside a warp from the Deformer palette.** Its eye did
  nothing and only picked the row, because the Parts palette's eye for
  the same mesh took its clicks (#79).
- **Creating a warp hid another part of the model.** A new deformer goes
  in beside what it wraps, and the hidden flags of the deformers after it
  stayed where they were, so a hidden one passed its flag to its
  neighbour. The flags now follow their deformers, also through paste
  (#81).
- **Change on a blend-shape parameter did nothing.** Change now moves an
  object's blend shape onto another blend-shape parameter it has no shape
  on yet (#80).
- **VTube Studio's connection could leave the model still.** One
  parameter VTube Studio sent that the open model lacks made the editor
  drop the whole frame of values, and adding a parameter changed the
  model's id so every frame after it was refused. Unknown parameters are
  now skipped and the id stays the same. Values from VTube Studio and
  other apps also wake the editor, so the model moves while it sits idle
  in the background, and returns to its pose once they stop.
- **The Allow connection prompt could sit unseen.** It opened under the
  API window or other palettes, so VTube Studio waited unapproved and the
  API log showed `PluginNotRegistered`. It now opens above every window
  and flashes the editor on the taskbar.
- **Godot 3: `model_path` showed Null in the Inspector** and could only
  be set from a script. It now shows and saves like the other properties.

## 0.6.4 (2026-12-04)
### Added
- **Select on a parameter.** Right-click a parameter's name (or its slider)
  and choose Select: every art mesh, warp deformer, rotation deformer and
  bone keyed on that parameter is picked at once, outlined on the canvas
  and highlighted in the Deformer palette, like Cubism's Select. Before,
  only the meshes were picked and the deformers were left out. When
  nothing is keyed on the parameter, a short notice says so and the
  current selection stays as it was.
- **Flip one key, paste a form mirrored.** The slider and 2D pad
  right-click menus have Flip this key horizontally / vertically and Paste
  form mirrored horizontally / vertically, beside Copy form and Paste form
  (Cubism's Paste Form Special with Invert Coordinates). Only the key the
  parameters sit on changes, mirrored across the object's own centre, so
  one side of a mouth can be copied and pasted mirrored onto the other
  without Flip turning every key around. On a rotation deformer or bone
  the key turns the other way instead. Each is one undo step and can be
  given a key in Settings > Keyboard (#71).
- **Duplicate a deformer alone.** Right-click a warp or rotation deformer,
  in the Deformer palette or on the canvas, and choose Duplicate Deformer
  Alone: a copy appears beside it with its parameters, every keyform and
  its blend shapes, without the meshes and deformers inside it. Edit >
  Paste Deformers Alone does the same with copied deformers (#72).
- **Bake Animation from Physics.** Animation > Bake Animation from
  Physics… runs the physics over the scene and writes the swing of the
  output parameters you tick as keys you can edit: hair sway, a bounce,
  ears. It settles the physics first, runs a looping scene twice so its
  start carries the swing its end leaves, and fits smooth curves with
  keys at each turn (within a tolerance you set, 0.5% by default) instead
  of a key on every frame, which is still offered. Baked parameters play
  their keys rather than live physics in that scene, and Give back to live
  physics undoes that (#68).
- **Eye on every row, and drag to show or hide many.** Every row of the
  Parts and Deformer palettes has its eye now, meshes inside a deformer
  and bone folders included, so a mesh in a group no longer has to be
  hidden by turning its opacity down. Press an eye and drag over the
  others, as in Cubism: each row you pass takes the state the first one
  got.
- **3D Rotation Expression.** Modeling > Parameter > 3D Rotation
  Expression… (Cubism 5.1's tool of the same name) registers the selected
  meshes, warps and rotation deformers, maps an X and/or a Y parameter,
  and writes their keyforms as the objects turned in 3D about a pivot and
  seen through a camera: a centre of rotation dragged on the canvas as a
  crosshair, an offset in Z so a nose swings further than the face, a dome
  that turns a flat plate like a ball, a perspective strength (0 is
  parallel) and the angle at the ends of each parameter. The default key
  stays the front, objects under deformers are written in their parent's
  frame, and the result is plain keyforms for hand editing, so it exports
  to every moc3 and is a starting base for head angles rather than
  keying each one from nothing.
- **Copy, cut and paste keys on the Timeline.** With the Timeline focused,
  Ctrl+C keeps the selected keys, Ctrl+X cuts them and Ctrl+V puts them
  back on their own rows with the earliest at the playhead and the rest
  as far after it as they were, interpolation included, so a pulse or a
  breath keyed once repeats with a seek and a paste. A pasted key
  replaces a key on its frame, a row the scene lacks is added for it, and
  the scene grows to reach keys pasted past its end. The key and row
  right-click menus have the same, and pasting through a composition
  layer follows the layer's speed.
- **Flip dialog.** Modeling > Edit Form > Flip… flips the selection
  horizontally and/or vertically, in place or within the parent deformer
  (Cubism's Invert: the object lands at the mirrored place in its parent's
  frame, so a copied eye crosses to the other side of the face), and
  offers "Parameters to reflect": the keys of each ticked parameter turn
  around on the flipped objects and everything inside them, so an eye
  copied and flipped keeps looking the way its twin does at ParamEyeBallX
  1 instead of the opposite way.
- **Breath in the Godot addons.** `AyatsuriModel` (Godot 4 and Godot 3)
  has a `breath` property, off by default. While on, the standard head,
  body and breath parameters swing on the slow sine waves the editor's
  Breath uses, on top of what scripts and motions set, so an idle model
  does not stand perfectly still; physics reacts to the swing.
- **Follow in the Godot addons.** `AyatsuriModel` has a `follow` property
  (Off, Mouse or Target), a `follow_target` point in the node's pixels,
  `follow_strength` and `follow_ease`, and a `look_at_point(point)`
  method. Mouse turns the model to face the pointer as the editor's
  Follow does; Target turns it to any point a script names. The look
  eases towards the point and drives the standard head, body and eyeball
  parameters the model has.
### Fixed
- **Bones made a warp stop moving its mesh.** Weighting a mesh inside a
  warp (hair keyed on Angle X and Y) to bones drawn outside it moved the
  mesh out of the warp without a word, so the angles stopped moving it.
  Now the bones move in under the mesh's warp instead, where they are
  drawn, and the warp bends the bones and the mesh together. When they
  can't (other meshes use them), binding says so. Drawing the bones with
  the warp selected puts them inside it from the start.
- **Holding V laid down hundreds of guide lines.** A held key repeats, and
  each repeat added another guide. V, H and G now add one guide per press,
  and never a second on top of one already there.
- **Flip moved a warp keyed on both sides of its default.** With a
  parameter's default between two keys (an iris keyed at -1 and 1), Flip
  mirrored across the first key's centre instead of the shape shown at
  rest, so the warp slid sideways (#67, possibly not the only cause).
  Flipping an object also mirrors its blend shapes now; they used to keep
  pulling the old way.
- **Nix: file dialogs open.** `rfd` loads `libdbus-1` at run time for the
  portal dialog, and the wrapped binaries had no dbus on their library
  path, so Open and Save did nothing. Fixed by @spoonypirate (#64) and
  @Arzumify (#76). Fixes #63.
- **The Brush Selection tool picked whole meshes, hidden ones included**, as
  the brush swept over them. A click now picks the mesh under the pointer the
  way the arrow tool does (Shift adds to the pick), and dragging paints weight
  onto the picked points only, as in Cubism. Meshes hidden by the eye, locked,
  or faded out by the pose take no paint.
- **Linux downloads refused to start on Ubuntu 24.04, Mint 22 and Debian 12**
  with `GLIBC_2.43 not found`: GitHub's `ubuntu-latest` runner moved to Ubuntu
  26.04, so 0.6.3 was built against glibc 2.43. Every Linux file now comes
  twice: the regular one (glibc 2.43 or newer) and a `-compat` one built on
  Ubuntu 22.04 for glibc 2.35 or newer. A compat install updates to compat
  builds. (#74)
- **PSD import rewritten over `tinypsd`.** The old `psd` crate (unmaintained
  since January 2024) threw away the folder record, never read layer masks,
  panicked on 16-bit files and had no zip decoder. Now: a hidden folder
  hides every layer in it; a folder's opacity and blend mode apply (as an
  offscreen part); raster and vector layer masks are multiplied into the
  layer's alpha, so a masked full-canvas fill no longer covers the whole
  model; 16 and 32-bit depth, zip compression, CMYK, indexed, duotone and
  bitmap colour all open; nested folders written with `lsdk` keep their
  tree; blend modes
  moc3 cannot carry (Difference, Subtract, Divide, Pin Light, Hard Mix,
  Darker and Lighter Color, Saturation, Luminosity, Dissolve) draw normal
  with a log line instead of silently. A clipped layer now clips only to a
  base in its own folder, as Photoshop and Clip Studio do. The reader is a
  vendored copy of tinypsd (crates/import/vendor) extended with what the
  published crate lacks: **PSB** (the large document format Clip Studio
  writes past 30,000 pixels), **Lab colour** and the **Fill slider**
  (`iOpa`), which multiplies into the layer's opacity.
- **A mesh whose texture page is missing draws nothing** in the GPU
  renderer, as the CPU renderer always did, instead of a white stand-in
  that made a bad import look like a white sheet over the model.
- **Flip drifted a keyed object sideways.** Flip mirrored every keyform
  across the box of all of them together, so a warp keyed to slide
  further one way than the other (an iris with more room on the nose side)
  moved off to the side with each flip, and a copied eye's iris ended up
  outside the eye at ParamEyeBallX 1. Flip Horizontally and Flip
  Vertically now mirror every keyform across the centre of the object's
  default form, so it stays where it is and its keyed slides mirror
  around it; a multi-selection no longer shifts across the middle of the
  pick. The Flip… dialog can instead mirror within the parent deformer's
  frame, the way Cubism's Invert does.
- **Godot 3: a flat layer over a masked region.** A Multiply-blend mesh
  with masks (a face shadow, a blush) drew unclipped in the Godot 3
  addon, as a coloured layer over everything under it, because the mask
  shader cut the mesh by its alpha and Godot 3's multiply blend ignores
  alpha; the shader now fades the colour to white where the mask cuts.
  The mask sheet is also cleared to transparent black explicitly and is
  sampled only once it has rendered (a masked mesh draws unmasked for
  its first frame instead of reading an unrendered sheet), and the addon
  warns once when a mask shader does not compile.
- **Copy and paste a form by right-click.** The slider's and 2D pad's
  menus offer **Copy form at this key** and **Paste form to this key**:
  the selected object's shape at the key dot under the right-click is
  copied, or the copied shape is pasted into that key, without moving
  the slider. On a pad the key dot pair is the keyform. It is the same
  clipboard as Copy form and Paste form (Ctrl+Shift+C and V), so a form
  copied one way pastes the other.
- **The Parameter palette's name column can be widened.** Drag the
  boundary between the names and the sliders (the cursor changes there)
  to make room for long names; rows, folders and 2D pads follow, and the
  width is remembered. Double-click the boundary to go back to the
  default.
- **Bones have their own colour.** Tool Details > Bone display settings
  > Bone color sets the colour bones are drawn in on the canvas; the
  default follows the primary colour, as mesh lines do. Bones no longer
  borrow the rotation deformer's handle colour.
- **Blend Form** (Modeling > Edit Form, Ctrl+Shift+B): Copy Form, move
  the parameters onto another key of the same object, and Blend Form
  mixes the copied shape into that keyform by an amount from 0 to 100
  percent, every channel at once (points, opacity, draw order, colours,
  a rotation deformer's angle and origin). The view follows the slider
  and Apply writes the blend as one undo step; 100 percent is a plain
  Paste Form.
- **Random Pose** (Modeling > Parameter): parameters move on their own
  so a rig can be checked without dragging every slider. Start and Stop
  play a pattern (Pattern A swings the standard head, eye, body and mouth
  parameters; Pattern B moves every ticked parameter at random; Posing
  does the same while the eyes, mouth and breath swing), Randomize throws
  one pose, Reset puts every parameter back on its default. A list ticks
  the parameters that take part, remembered across projects, with
  parameters written by physics left out by default. Values only: no
  keyform changes and nothing to undo.
- **A Godot 4 addon.** `ayatsuri2d-godot-<version>.zip` unzips into a
  Godot 4.2 project and adds an `AyatsuriModel` node that loads an `.aom`
  or a `.moc3` bundle and draws it on the 2D canvas at its size in pixels.
  Scripts set parameters and part opacities, play motions and
  expressions, run physics and wind, and get a `motion_event` signal for
  the events a motion fires. Normal, Additive and Multiply blending and
  masks are drawn; inverted masks and the advanced blends of moc3 5.3 are
  not yet. It runs on the same runtime library as the Unity package, for
  Windows, Linux and macOS.
- **A Godot 3 addon.** `ayatsuri2d-godot3-<version>.zip` unzips into a
  Godot 3.5 or 3.6 project and adds `AyatsuriModel` as a NativeScript for
  a `Node2D`, with the Godot 4 addon's methods, properties and
  `motion_event` signal, name for name, and the same units. It is a
  GDNative library over the revived Rust binding (`gdnative` 0.11.3, with
  its binding generator moved to a current bindgen), on the same runtime
  as the other addons. Masks, inverted masks included, are drawn through
  an offscreen mask sheet and a small shader, since Godot 3 has no canvas
  groups. For Windows, Linux (x64 and ARM64) and macOS.
- **Work Time** (Window menu): how long the open project has been worked
  on, counted only while you are doing something (it stops half a minute
  after your last input and resumes on the next) and saved in the `.aom`,
  so it carries across sessions. Pause and reset buttons. For pricing a
  commission by the hours it took.
- **Mesh duplication**, as in Cubism: copy an art mesh (Ctrl+C with it
  selected), open another mesh in Mesh Edit and paste (Ctrl+V): the
  copied mesh's points and faces land at the same canvas spots. Several
  meshes copy together. Points that land on existing ones merge; clear
  the target first for an exact duplicate, then mirror it with Mirror
  Edit for the other side.
- **Sphere Warp** (Modeling > Deformer > Sphere Warp…): writes a warp
  deformer's keyforms on two parameters, Angle X and Angle Y by default, so
  the grid turns like the visible face of a sphere: the centre swings
  toward the turn and the leaving side foreshortens. Pick the keys to
  write, the depth of the lift (1 is a full hemisphere, 0 stays flat) and
  the turn at the parameters' ends. The default key is the front and the
  result is plain warp keyforms, so it exports to every moc3 version and
  every key can be edited afterwards. Made for eyes, balls and chests.

### Changed
- **The log says what a model looks like.** With the log level at debug
  (Settings > General), opening a model writes one line per layer as the
  file gave it (bounds, visibility, opacity, clipping, blend, how much of
  it is painted), one per part and page, one per mesh as the renderer
  sees it at the default pose, and a summary of the first frame handed
  to the GPU. A model that draws wrong on a machine we cannot sit at can
  be diagnosed from the log, without the file.

### Fixed
- **Godot addons: a moc3 bundle drew as a white silhouette.** The texture
  pages of a `.model3.json` bundle were taken only from the resources
  Godot had imported, so a bundle outside the project, one Godot had not
  imported yet, or an export that kept the PNGs as plain files left every
  mesh untextured. Both addons now read the PNG file itself when there is
  no imported resource, and say in the output which page could not be
  found at all.
- **Right-click a key dot to jump to that key.** On a slider or a 2D pad
  the key dots now light up under the pointer, with the hand cursor, and
  a right-click on one moves the slider exactly onto that key before the
  menu opens, so Key color, Delete Keyform and the rest act on that key.
  Before, the snap worked only when the pointer was close to the track and
  the menu stayed shut, so it took a second right-click. Left-click and
  drag are unchanged.
- **Add Keys at Min, Default and Max on a parameter whose default sits on
  an end** (0, 0, 1 most often) adds the two distinct keys, as before, but
  now says so: the log names the keys added and that the default sits on
  the minimum or maximum, instead of listing the same value twice.
- **The Bones hint in Settings > Experimental was stale.** It still said
  moc3 export does not carry bones; they have exported to moc3 and cmo3,
  baked into deformers, since 0.6.2. The hint now says so.
- **Dropping a mesh on a deformer could also move it into a part** (#66):
  a palette row scrolled out of sight kept its place under whatever
  panel sat there, so a drop in the Deformer palette could land on an
  unseen Parts palette row too, moving the mesh twice (two undos to take
  back). Drop targets now take the pointer only on the row as shown.
- **Binding glue nudged the art.** Two points within the bind distance
  were bound as they were, and the glue then held them at their midpoint,
  so both meshes shifted by up to that distance the moment they were
  glued (a lip line moving, a jaw edge creeping). Binding now moves each
  pair onto its midpoint once, the art sliding under the points, so gluing
  changes nothing on screen, as Cubism's overlapping points do.
- **A right-click on a 2D pad snaps to the key dot under it**, as it does
  on a slider, so the menu that opens acts on that key.
- **Render and Export Animation locked the frame to the canvas's shape**
  (#65): the height always followed the width. Untick **Keep the canvas
  shape** in the Render window to set the width and height apart; the
  canvas is fitted inside and centred, and the rest is the background,
  so a tall model renders into a 1920 by 1080 video. The preview shows
  the frame as it will come out.
- **Hidden layers vanished on import.** A layer the artist had hidden,
  or left at 0% opacity (a flat shape kept as a mask, most often), was
  left out when a PSD, Krita or Clip Studio file was opened or
  re-imported. Such layers now come in as hidden meshes with their
  pixels whole, as Cubism keeps them; the eye in the Part palette shows
  them again.
- **Hidden meshes came back shown after a save.** What the eye in the
  Part, Deformer and Bones palettes hid is now saved in the `.aom` and
  hidden again when the project opens. It stays a view setting: exports
  are unchanged.

## 0.6.3 (2026-11-22)

A bug-fix release for cmo3: projects exported for Cubism Editor had their
layers shifted in the Model Image view and lost 5.3 blend modes, and
models with a layer on the canvas edge could not be exported at all.
Also PNG and JPEG import as layers and as guide images, updates without
a GitHub key, and a hand-run macOS test build.

### Added
- **Import Image as Layer** (File menu): a PNG or JPEG joins the model as
  one new mesh, centred on the canvas and clipped to it like a paint
  layer. Opening a PNG or JPEG from the Open dialog, or dropping one on
  the window, makes a new model with the picture as its canvas.
- **Guide images** (File > Import Guide Image…): a PNG or JPEG laid under
  the model, or over it, to draw and place parts against. Each has its
  own place, scale, opacity and visibility in View > Guide Line > Guide
  Images…, and they are saved with the project but never exported.

### Changed
- **Updates no longer need a GitHub key.** The repository is public again,
  so the update check and the in-app update download go to GitHub without
  one. The key field is gone from Settings > Updates, and a key saved by an
  earlier version is deleted at start.

### Fixed
- **cmo3 projects using Cubism 5.3 blend modes** (Darken, Screen, Color
  Dodge and the rest) were written with a Cubism 5.0 target, so the Editor
  flagged "the selected target version does not support Blend mode" and
  drew those meshes plain. A model using a 5.3 blend or alpha mode now
  targets 5.3.
- **cmo3 export: layers shifted in Cubism Editor's Model Image view** while
  the Texture Atlas view was right. The cached copy of each layer is padded
  to a multiple of 64 pixels and the project must say so; written as
  identity, the Editor drew every layer stretched by its padding from its
  top-left corner. The padding affine is now written.
- **cmo3 import** read every warp deformer as bilinear, ignoring the
  project's isQuadTransform; triangle-split warps now come in as such.
  Deformers also keep the Parts folder they sit in, and a part or mesh
  name that starts with a space keeps it.
- **cmo3 export refused models with a layer on the canvas edge** ("the
  packer moved its art"): the art crop grew a pixel past the canvas and
  the atlas packer clipped it back. The crop now stays inside the canvas,
  where Cubism's own import clips layers too.

## 0.6.2 (2026-11-14)

Bones, behind Settings > Experimental > Bones: weighted bones with
painting, auto weights, IK, a Bones palette with folders and armatures in
the Deformer palette. Also a Unity package, Revert to Original, draw order
per key, smoother deform paths, the stroke pen out of Experimental,
packaging recipes for Linux distributions, and a run of export and texture
atlas fixes.

### Added
- **Unity package** (`sdk/unity`, Unity 2022.3 or newer, Built-in and
  URP): drop an `.aom`, or a `.moc3` bundle with its model3.json, into a
  project and drag the model into a scene. Scripts set parameters and
  part opacities, play motions and expressions, and turn physics and wind
  on; the model draws as one mesh with stencil masks and Normal, Additive
  and Multiply blending. Releases carry `ayatsuri2d-unity-<version>.tgz`
  with the library for Windows, macOS, Linux, Android (ARM64) and iOS,
  installed with Package Manager > Add package from tarball.

- **Revert to Original** (Modeling > Edit Form), as in Cubism 5.2: the
  selected meshes and deformers go back to their original shape in the
  keyform the parameters sit on, wherever their parents have moved since.
  A deformer's original shape is taken when it is made and each time a key
  is added (untick Auto update in the Inspector to keep it); a mesh's when
  its first key is added, which is the art as imported. Update Original
  Shape takes it by hand, Delete Original Shape of All Deformers forgets
  them, and an object with none goes back to its default pose. The
  Inspector shows when each was taken.
- **Draw order per key**: with the parameters on a key, the Inspector's
  Draw order sets that key's order only, so a mesh or offscreen part can
  move in front or behind as a parameter turns (a hand passing in front
  of the body). Between keys the field shows the blended order and a
  change moves every key by the same amount, as before.
- **Bones in the format and the runtime**: an `.aom` model can now hold
  bones, and art meshes weighted to them, with as many bones per vertex
  as the rig needs. A bone turns, moves and scales over its parameters like a
  rotation deformer, and anything placed under it without weights follows
  it the same way. A bone can also scale its two axes by different
  amounts and shear them, keyed over parameters like its angle, and a
  bone under such a bone takes on its whole shape. Each bone can choose
  what it takes from its parent: everything, only its position, its
  position and scale, or its position and turn with or without its
  mirroring. A chain of one or two bones can reach for a target bone
  (IK): one bone points at it, two bend at the joint between them, to the
  side the rig chooses, so the end of the chain lands on it, and straighten
  toward it when it is too far. How strongly the chain follows the target
  can be keyed over parameters, and everything under the chain, weighted
  meshes included, moves with it. A weighted mesh bends smoothly between the bones it is
  weighted to, and sits exactly where it was drawn when every parameter
  is at its default. Such models load and play in the runtime and in the
  editor's viewport, and export to moc3 and cmo3 (see below).
- **Bone tools in the editor**, behind Settings > Experimental > Bones,
  which is off by default. The Bone tool draws a bone by dragging from
  its joint to its tip; starting a drag on any bone's tip or joint dot
  starts there and draws its child, so a chain is drawn one joint after another. Bones show in
  the viewport as tapered shapes and in the Deformer palette like
  rotation deformers, and take keys on parameters the same way: drag a
  bone with the arrow to turn it, its joint to move it, and set its
  angle, origin, scale on each axis, shear, length and what it takes from
  its parent in the Inspector. Auto weights binds a mesh to the picked
  bones by distance, with a Smoothness setting, and moves the mesh under
  the deformer the bones need without moving it on screen. Weight Paint
  brushes one bone's weights over a heat map (blue none, red all) with
  Add, Subtract, Smooth and Replace, a radius, a strength and pen
  pressure; each stroke is one undo step and keeps every point's weights
  adding up. Turning or moving a bone bends the meshes weighted to it,
  and they stay bent after you let go, whether or not the bone has keys;
  hold Ctrl to move a bone without bending them (the bone shows its new
  pose while it is dragged). Pick several bones at once with Ctrl or
  Shift+click, a box dragged over them with the arrow, or the Deformer
  palette, then drag any of them to turn, move or scale them all
  together, each about its own joint, in one undo step. The Inspector lists a
  weighted mesh's bones, can remove its weights, and has Set bind pose,
  which makes the mesh show its own shape with the bones as they sit
  now. Add IK makes one or two picked bones reach for the bone
  picked last, with its mix and bend direction keyed over parameters in
  the Inspector. Deleting, wrapping or reordering deformers keeps every
  mesh's weights and IK on the right bones; a deleted bone's weight goes
  to the other bones of each point.
- **Bones export to moc3 and cmo3**: a model with bones, weights and IK
  now exports, its bones baked into what Cubism's runtimes already read.
  A bone that turns, moves and scales evenly goes out as a rotation
  deformer and moves exactly as it did. One that shears, scales its axes
  apart or takes only part of its parent's frame becomes a warp in its
  place, exact at every key. A weighted mesh goes under the deepest bone
  all its bones share, with a keyform at every key of the bones below
  that one, and an IK chain gets its solved turns as keyforms, sampled
  closely. Between keys the warps and meshes follow a curve through the
  keys (extended interpolation, with keys added where an axis has only
  two). Bones keyed on a blend shape parameter move their weighted meshes
  too: the mesh gets a blend shape on that parameter, exact at the bones'
  keys, with keys added between them. The export dialog says what the
  bones became and how far the export strays from the editor, at the keys
  and between them. The model in the editor keeps its bones.
- **Bones palette** (with Settings > Experimental > Bones on, beside the
  Deformer palette): every bone as its parent and child tree, filed in
  folders you name, so a rig with many bones stays easy to find your way
  around. A folder holds whole chains: drag any bone onto a folder (or
  use Move to Folder) and its chain goes with it, and deleting a folder
  moves its bones back to the top level. Rows pick bones the way the
  Deformer palette does, Ctrl or Shift for several, and the canvas
  follows; the first bone of an IK chain shows a target mark. Drawing a
  bone with the Bone tool now asks for its name and ID first (Close makes
  no bone), and a new chain drawn for a mesh files itself into a folder
  named after that mesh, such as `front_bang_bones`. The Deformer palette
  can leave bones out with its bone button. Folders are saved in the
  `.aom`; older files open with every bone at the top level.
- **Armatures in the Deformer palette**: with Bones on, each bone folder
  also shows in the Deformer palette as an armature row, where its first
  chain sits in the tree, with its bones under it. A folder whose chains
  hang from different deformers shows under each of them, so every bone
  stays under its real parent. Click an armature to pick all its bones
  (Ctrl to add them to the pick), drop a bone on it to file its chain
  there, and double-click or right-click it to rename it; opening and
  closing it opens and closes the folder in the Bones palette too.
  Searching for a folder's name shows its bones. The palette's bone
  button hides armatures along with the bones.
- **Bones show on the canvas as deformers do**: the Bone and Weight Paint
  tools show every bone; with any other tool only the chains of the
  picked bones show, along with the bones of the picked mesh and of the
  mesh under the pointer (the bones it is weighted to, the bone it hangs
  from, and the chains in its own `<mesh>_bones` folder).
- **Packaging recipes for Linux distributions**: build recipes for Arch
  Linux, Debian and Ubuntu, and Fedora, all building from source,
  are ready for when the source is public, so Ayatsuri2D can be offered
  through each system's own package manager. The app's store listing now
  shows screenshots and the notes of every release.

### Fixed

- Physics made in the editor works in VTube Studio. A new physics rig had
  no gravity set, and the physics file went out with gravity (0, 0);
  runtimes that pull pendulums along gravity then held every output at
  one end, so hair sat swept to the side and never swung. A rig with no
  gravity now goes out pulling straight down, as Cubism's do.
- Export as cmo3 works for a model with no physics. The check run on
  every written project wanted a physics setting selected, so a project
  without one was refused before it was saved.
- The Discord invite in the app, README and code of conduct works again:
  it points at the new invite, which does not expire.
- Meshes pasted from another project (or copied before saving and pasted
  after) no longer vanish when the texture atlas is made. The copy took
  the clip box of the mesh after it, so the atlas cut its art away, and
  the meshes after it showed the wrong names and visibility.
- A copied mesh moved off its original in the texture atlas editor keeps
  its art. Copies share one place in the atlas; one dragged to a place of
  its own came out blank when the atlas was applied.
- A flipped mesh (a copied side of hair flipped to the other side, or a
  mesh under a flipped deformer) no longer vanishes in VTube Studio. Its
  triangles face away once mirrored, and Cubism's runtimes cull meshes
  that are not double-sided. Flip now turns Double-sided on for what it
  mirrors, new meshes start double-sided as in Cubism Editor, and the
  moc3 export writes any mesh flipped by an older build double-sided,
  without a warning.
- Exported textures no longer draw a dark line along every mesh's edge in
  VTube Studio. The clear pixels around the art were black, and runtimes
  blend them into the edge; they now take the colour of the nearest art.
- Revert to Original follows Cubism's rules for when a shape is taken: a
  key added takes it only on an object with no keys yet, so a deformer
  keyed while bent no longer takes the bend as its original. A deformer
  with nothing recorded shows Uncreated and Revert leaves it alone.
- The Inspector's Original shape reads as Cubism's: the time in your own
  time zone with seconds (2026/11/04 01:10:05) and how it was taken
  (Deformer creation, Key addition, Manual Update), with Auto Update below.
- The texture atlas no longer darkens the soft edge of art it scales, which
  drew a thin dark line wherever one part lies over another, in the editor
  and in VTube Studio. A scaled piece mixed the clear black around its art
  into the edge; that space now takes the art's colour first.
- Export no longer freezes the editor: the texture pages are worked out
  and written on their own threads while a card shows the export running.
- The stroke mesh tool draws single-vertex lines (1 across) onto a mesh
  with no triangles. It refused before ("the mesh could not be rebuilt"),
  and new points placed on such a mesh no longer pile onto its old ones.

### Changed

- Linux downloads are built on Ubuntu 24.04 and need glibc 2.39 or newer
  (Ubuntu 24.04, Debian 13, Fedora 40 and later). Ubuntu 22.04, Mint 21
  and Debian 12 can build from source.
- CONTRIBUTING.md: AI tools may be used for code too. Every contribution
  is reviewed, can be turned down, and should say which parts an AI tool
  wrote.
- Deform paths bend smoothly. Inside the path width the mesh keeps its
  spacing and bends gently, instead of the points near the dragged
  control point turning as one stiff piece with a kink at the edge of the
  circle; a small width or 0% hardness follows the path freely, as
  Temporary Path does. Ctrl+drag moves a control point without bending
  the mesh, Shift+drag moves it straight, and the art bends while the
  point is dragged, not only when it is let go.
- The app's publisher, package maintainer and copyright now read
  Ayatsuri2D, and the Linux app id is `io.github.Ayatsuri2D.Ayatsuri2D`. The
  Linux installer removes the menu entry an older install left under the
  previous id, so the menu shows Ayatsuri2D once.
- Stroke mesh-mapping is no longer experimental: its pen is always in
  Mesh Edit's tool details, and Settings > Experimental no longer lists
  it.
- The project moved to a private repository,
  github.com/Ayatsuri2D/ayatsuri_2d, and every link in the app,
  README and packages points there.
- The About window and README now credit the Ayatsuri2D organization,
  which maintains the project.
- Updates need the GitHub key from the Discord server: paste it into
  Settings > Updates > GitHub key. The update check and downloads send it
  to GitHub's API only, and it is kept in the preferences folder (readable
  only by you on Linux). Without a key, the check says where to get one.

## 0.6.1 (2026-11-01)

Requests from Discord testing: texture atlas pieces that scale and turn,
copy and paste for deformers, Edit Mesh on several meshes, Breath, wire
colours, deleting edges by dragging, and a run of fixes, among them
rotation deformers that now turn one keyform at a time. Linux downloads
are now signed.

### Added

- **Nix flake** (contributed by @Arzumify): `nix run` starts Ayatsuri2D
  and `nix profile install` installs it, with the desktop entry, file type
  and icons, and nixpkgs' ffmpeg for video export. `nix develop` gives a
  shell with everything needed to build it.
- **Scale and turn pieces in the Texture Atlas**: a selected piece has its
  own scale and quarter-turn buttons, and Scale with Fill page sizes every
  piece together, as far up as they still fit one page (a bigger page no
  longer leaves them crowded in one corner). The uvs and the copied pixels
  follow the scale and turn. The GPU memory warning for pages over 8192 px
  is now a small red toast in the corner of the page view, closed with its x.
  The selected piece has handles on the page: drag a corner to scale it
  about the opposite corner, or the knob above it to turn it a quarter at
  a time (a click turns it right).
- **Texture size on moc3 export**: Resize on export writes each texture
  page with its longer side up to 49152 px, for the files only; the model
  and the editor keep their own pages, which the GPU can hold.
- **Copy and paste deformers with their layers**: Ctrl+C with deformers
  selected copies each with every deformer and art mesh under it, keys,
  blend shapes and all; Ctrl+V pastes copies (IDs ending in _copy) with
  the copied art meshes under the copied deformers, picked to move
  together, as Cubism copies objects. Into another model parameters match
  by ID (made when missing), and a deformer whose parent is not there is
  carried into canvas space. Art meshes' blend shapes now keep their
  parameters when pasted into another model too.
- **Mirror Edit mirrors new points and strokes**: with Mirror Edit on, a
  point added in Mesh Edit gets its mirror across the axis (splitting the
  face it lands in, or joined to the mirrors of its lines), in the same
  undo step, as Cubism's Add vertex does; and each stroke of the stroke
  tool gets a mirrored copy, shown thin while drawing. A stroke crossing
  the axis stays single.
- **Wire colours for art meshes**: Selected mesh color override, under
  ArtMesh display settings in Tool Details, sets a colour for the selected
  meshes, and their lines and points draw in it
  (in the selection overlay and in Mesh Edit) to tell neighbouring meshes
  apart. Saved with the model; the × goes back to the overlay colour.
- **Move picked points together in Mesh Edit**: drag any picked point and
  the whole pick moves with it, in one undo step, sliding over the art like
  a single point does. In Select points mode a drag that starts on a picked
  point moves the pick instead of drawing a lasso. Ctrl+A in Mesh Edit
  picks every point of the mesh (it selected every mesh before).
- **Move the Mirror Edit axis**: drag the axis by its Mirror tab on the
  canvas, or put it at the canvas centre or the centre of the picked points
  from Tool Details, as Cubism's axis position does.
- **Edit Mesh on several meshes** (#47): with several meshes picked, Edit
  Mesh takes them all. The others show faintly, a click on one in the Move
  mode edits it next, and Auto Mesh in the Edit Mesh dialog runs on all of
  them. ArtMesh > Edit Mesh (Solo) does the same with everything else
  hidden until it ends. Done or Cancel covers the whole session. In Mesh
  Edit, S dims everything but the mesh being edited (in Solo's inactive
  color) and keeps the editing on it,
  until S again; the model's Solo is left as it was.
- **Breath** (#50): the Breath button beside Follow makes the model idle in
  the preview, as the Cubism SDK's breath does: each listed parameter moves
  by (offset + peak * sin(2 pi t / cycle)) * weight, and physics reacts to
  it. Right-click the button to choose the parameters and their numbers;
  the SDK sample's set (angles, body angle and ParamBreath) is the default.
  Only the preview moves: keyforms and exports are untouched.
- **Delete edges by dragging** (#46): in Mesh Edit, a drag with the Delete
  edge tool that starts off a point removes every edge and line it crosses,
  marked red as it goes, in one undo step. The faces on those edges go and
  the points stay.
- **Pick a physics group's outputs as it is made**: Add group asks for a
  name and the parameters the group drives, and marks any parameter another
  group already drives, so two groups no longer fight over one output and
  leave one seeming not to work.
- **IDs when creating deformers and parameters** (#48): the New Deformer
  dialog has an ID field beside the name, and both dialogs start from the
  last ID made, counted on (Head_Rotation gives Head_Rotation2), so a run
  of similar IDs needs one edit each. Spaces typed into an ID become `_`.
- **Remove a shortcut**: the × beside a shortcut in Settings > Keyboard
  leaves that action with no key, its default included, so a default such
  as Ctrl+R for Auto connect edges no longer fires by accident. Reset
  brings the default back.

- **Signed Linux releases**: `SHA256SUMS.txt` comes with a signature,
  `SHA256SUMS.txt.asc`, and the `.rpm` is signed, both with the Ayatsuri2D
  release key in `packaging/linux/ayatsuri2d-signing-key.asc`. The README
  shows how to check a download.

### Fixed

- **Select children picks everything under the deformer**: it only picked
  the art meshes right under it; now it picks every deformer and art mesh
  under it, at any depth. In the Deformer palette, Shift+click from a
  deformer down to an art mesh picks every row between, deformers and art
  meshes alike. Moving, re-parenting and flipping a pick act on its
  outermost deformers, so nothing moves twice.

- **Texture atlas pages up to the GPU's own limit**: the GPU was asked
  for 8192 px textures at most whatever it could take, so the atlas's page
  size stopped at 8192. It now asks for the card's limit, 16384 or 32768
  on most.
- **Stroke mesh on a mesh left with a point or two**: after Clear and a
  point or two placed by hand, a stroke failed ("the mesh could not be
  rebuilt") or piled its points onto the few there were. The stroke, Auto
  Mesh and a paste now place the new mesh on the art as it was on entering
  Mesh Edit whenever the mesh has under three points or no faces.
- **Blend shapes stay put when their object moves**: a mesh or warp put
  under a new deformer (or moved to another parent) had its blend shape
  keyforms left in the old space, so the shapes jumped. Editing the base
  form (Temporary Deform, moving points or a warp grid at the default
  pose) left the shapes behind too, pulling the art back towards where it
  was; they now take the same move.
- **The pendulum preview follows a length as it is dragged**: shrinking a
  node's length drew the chain longer (and growing it shorter) until the
  mouse was let go, because the view's scale followed the new value while
  the chain still came from the running physics with the old one.
- **The launcher starts the editor when its splash can't open** (#49): on
  desktops that refuse the splash's transparent window, such as Linux Mint,
  nothing started at all. The editor now starts without the splash.
- **Edit Mesh no longer shifts the art after many edits**: a moved or
  added point took its texture spot from the mesh as edited so far, so on
  a mesh under a warp (or posed off its rest) each edit's small error fed
  the next and the art drifted further the more was edited. The spot now
  comes from the art as Mesh Edit shows it, read where the point is
  actually drawn: under a bent warp a moved or added point lands a little
  off the pointer, and reading the art at the pointer still shifted it a
  pixel or two when Mesh Edit ended.
- **Replicate parameters copies the whole pick**: with several parameters
  picked it copied only the one right-clicked, and copies of parameters
  with the same name came out with the same name too. It now copies each
  picked parameter once, every copy's ID and name are new, and the copy
  keeps its parameter's colour and every setting, Blend Shape included
  (a copy of a blend shape parameter came out as a normal one).
- **Shortcuts no longer fire while typing**: in a text field such as
  Rename only Save still works, since a capital letter is Shift+key and
  Ctrl+Z or Ctrl+C belong to the field. While a dialog is open, keys
  without Ctrl or Alt (the tool picks) stay quiet. The Edit Mesh panel is
  not a dialog in this sense, so S (Solo) and the tool keys work in Mesh
  Edit, and Solo there shows every mesh being edited.
- **A rotation deformer turns in one keyform**: dragging its handle turned
  every keyform at once, so a key set at one parameter value showed the
  same angle at all the others and the parameter rotated nothing. The
  turn now goes into the keyform the parameters sit on, as in Cubism,
  and between keys it says to move onto one first. Ctrl+drag still turns
  the deformer on every keyform while what it holds stays put.

### Thanks

- **[@seoriboi](https://github.com/seoriboi)** suggested features and
  reported bugs for this version. Thank you!

## 0.6.0 (2026-10-29)

Blend shapes, the feature promised for the end of October: on every kind
of object, with weight limits, in moc3 from 4.2 on. Alongside them come
multiply and screen colours, offscreen parts, a run of Cubism tools for
meshes and the Parts palette, and the requests from Discord testing.

### Added

- **Blend shapes** (#23), as in Cubism 5.0: mark a parameter as a blend
  shape and its keys add a difference on top of everything else, instead
  of blending with the other parameters. They work on art meshes, warp and
  rotation deformers and parts (glue keeps the ones it is imported with),
  and change shape, opacity, multiply
  and screen colour, angle, origin, scale and draw order. Add Keys, the
  grid tools, the rotation handle and the opacity and colour rows edit the
  key you sit on, and the Inspector says when a blend shape key is the one
  being edited.
- **Weight limits for blend shapes** (#24): Parameter palette menu > Limit
  Settings for Blend Shape Weights. Another parameter scales a blend
  shape's weight along a graph, from a preset or drawn by Edit Graph, on
  meshes, deformers and parts.
- **Multiply and screen colour per keyform** (#26), as in Cubism 4.2: tint
  meshes and deformers per key in the Inspector. They go into moc3 4.2 and
  later and into .cmo3, and come back from both.
- **Offscreen drawing on parts** (#25), Cubism 5.3's way: a part draws its
  children as one layer, with its own opacity, blend mode and clipping, so
  overlapping children show no seams. PSD folders that blend as a whole
  (not pass-through, not plain Normal at 100%) import as offscreen parts.
  moc3 5.3 stores them, blend shapes on their opacity included; older
  versions say what they drop.
- **moc3 export of all of it**: blend shapes on meshes and warps from 4.2,
  on rotations, parts and glue from 5.0, offscreen parts from 5.3. The
  layout was checked against an open reference core, which reads the files
  back and plays them as we do.
- **Clip by in one row**: type part of a mesh's name or ID and pick it from
  the list, paste IDs (`A, B, C`) and press Enter, or pick masks on the
  canvas. The masks show as chips under the field. **Copy ID** on a mesh
  (right-click, or the button beside its ID in the Inspector) and the copy
  button by Clip by put IDs on the clipboard for another mesh, and a mesh
  copied with Ctrl+C pastes into Clip by as its ID.
- **Conversion division in Tool Details**: select a warp, type the new
  columns and rows and press Apply. The Inspector shows it too, and a
  warp's blend shapes now follow a division change.
- **Model Template** (Modeling > Model Template): Live2D's Standard
  Parameter List, 27 or all 40, filed into the standard groups with the
  IDs face trackers and VTube Studio expect. Save your own model's
  parameters, ranges and folders as a template for the next model.
- **Parts palette as in Cubism**: drag parts and meshes to reorder and
  regroup them, New Part, and Group into New Part on the context menu.
- **Rename parts and art meshes and edit their IDs**, from the Parts and
  Deformer palettes. F2 renames the selected part, deformer or art mesh,
  or opens Edit Parameter on the selected parameter.
- **Automatic mesh generator settings and presets** as in Cubism. Auto
  mesh starts from the layer's art and runs a row of points down thin
  strokes instead of boxing them in.
- **Drawn lines guide Auto connect**, and Add vertex chains as in Cubism.
- **View > Solo**, **Highlight Deformer's Child Elements** and **Highlight
  Overlapping Polygons**, as in Cubism.
- **Custom texture atlas page sizes**, up to what your GPU takes.
- **Verify placement** in the Texture Atlas, as in Cubism: pieces that
  overlap another or reach past the page show in red, with a count, and
  the button selects them one by one.
- **Texture Atlas View** (T, or View menu), as in Cubism: the canvas shows
  every pixel each mesh covers on the atlas, as the export will, so a
  mesh grown over its neighbour shows it.
- **A shortcut for every menu action** in Settings > Keyboard: tools such
  as the Deform Brush, Extended Interpolation and the other parameter
  commands, the File, View, Window and Help items, and more. New keys:
  F2 renames the selected object, Shift+F2 the selected deformer (or the
  selected mesh's), D picks the Deform Brush, Ctrl+Shift+I opens Extended
  Interpolation, Ctrl+Alt+C copies the selected meshes' IDs, Ctrl+, opens
  Settings and Ctrl+Q exits; Ctrl+Shift+N (New Animation) and Ctrl+T
  (Texture Atlas) are Cubism's. The rest have no key until you pick one;
  menus and toolbar tips show the keys.
- **Shift holds a Deform Brush stroke** to the X or Y axis, whichever it
  moves along first.
- **Experimental features** (Settings > General, at the bottom): one
  switch for all of them and one per feature. In this release: clip
  groups, inherited clipping (exported to moc3 as hidden helper masks) and
  stroke mesh-mapping, whose 1, 2 and 3 vertices across lay the mesh out
  as Cubism's do.
- **Change the draw order of all ArtMeshes** (Modeling > ArtMesh), as in
  Cubism: every mesh gets its own draw order in Parts palette order, the
  top row highest, spaced evenly across 0 to 1000 (Auto setup) or by a
  chosen interval. Models imported from PSD, Krita, Clip Studio and the
  other paint formats come in at 500 all round, as Cubism's do; this
  spreads them out without changing how they stack. Meshes in a draw
  order group keep theirs.
- **Delete parts** in the Parts palette, as in Cubism: Delete or
  Backspace (or Delete in the right-click menu) removes the selected parts
  with everything inside them. **Delete Part (Child objects will remain)**
  removes only the parts and moves their contents up to the parent part.
  Undo brings the parts back with their names.

### Changed

- **The runtime is MIT**: `ayatsuri-core`, `ayatsuri-format` and
  `ayatsuri-import`, everything the C ABI links, move from GPL-3.0 to MIT,
  so closed games and apps can embed Ayatsuri2D models through the
  Apache-2.0 C ABI. The editor stays GPL-3.0. See LICENSING.md.
- **The texture atlas waits for export**: leaving Mesh Edit no longer lays
  the atlas out again by itself, so rigging and animating never rewrite
  the textures. When a mesh has grown past its art, the moc3 export says
  so and offers **Lay out the atlas**; Settings can turn the old automatic
  layout back on.
- **Opening a PSD, Krita or Clip Studio file no longer packs a texture
  atlas**, as in Cubism: each layer keeps a texture of its own, saved in
  the .aom, so the paint file isn't needed afterwards. Make the atlas in
  Modeling > Texture Atlas when you're ready; until then the Texture
  panel shows no pages, and it and the moc3 export offer to make it.
- **Delete edge keeps the other lines**: cutting one side of a triangle
  leaves its other two sides as lines instead of removing them too.
- **Parameters drag like layers**, into and out of folders.
- **Clicking another mesh inside the selected one's box** switches to it
  instead of grabbing the box.
- **Blend shape keys** draw as rectangles, with a border on the base key,
  as in Cubism.
- **Every dialog's close button** sits in its top right corner, however
  wide the dialog comes out.

### Fixed

- **Security updates: zip 9.0.5 and rustls 0.23.46.** zip fixes a critical
  advisory in how ZIP archives are read (used by the importer and the
  updater); rustls fixes five advisories in the TLS library the update
  check connects with.
- **Points paste into a cleared mesh, and strokes draw on a mesh with no
  faces**: both placed new points only from the mesh's own faces, so after
  Clear a paste did nothing until a triangle was made, and a stroke failed
  the same way. They now place the points on the art as it was when Mesh
  Edit began, as a click does, or on any three points not in a line.
- **Deform paths bend the art smoothly, as in Cubism**: the path is one
  smooth curve through its points (it was straight lines between them, so
  the mesh creased at every point), and the whole mesh follows it. Deform
  Path width and hardness now work as Cubism's do: around the point being
  dragged the mesh holds its shape and turns as one piece, instead of the
  width marking how far the path reached.
- **Temporary Path Deformation no longer folds the art over a few drags**:
  after each drag the art was tied again to the bent path, so points on the
  inside of a bend jumped to other parts of it. The ties made on the path
  as laid are kept, and its curve no longer overshoots where points sit
  unevenly.
- **Deform Path places points with a pen**: a pen tap moves a few pixels
  and was read as a drag, so no point went down. A short press now places
  one, and at edit level 1, where paths are hidden, the tool says to switch
  to level 2 or 3 instead of ignoring the clicks.
- **Perspective corners no longer jump mid-drag**: a corner picked the
  side it keeps to from the drag every frame, so a drag near the diagonal
  flipped the taper from one side to the other. The side is now chosen
  once the drag has gone 6 px and holds until release. A drag that would
  fold the box over itself is not taken, so the art cannot turn inside out
  (as in Krita).
- **Blend shape keys on warps, rotation deformers and parts did not show**
  on the Parameter palette's sliders: only art meshes' were counted, so a
  key added to a deformer looked as if it had not been added. They show
  now as squares, in the key's colour like any other key, and a blend
  shape parameter's slider handle is a square too.
- **Extended interpolation's keyframes show on the slider**: the keys its
  Score adds between each pair of keys (where the moc3 export writes them)
  are marked as small hollow dots.
- **Pasted copies drew over everything**: a pasted mesh went to the end
  of the stacking, so at a tied draw order (500 after an import) a copied
  eye drew over the hair. Copies now go in as one block just above the
  front-most of their originals.
- **Pasted copies clip to each other**: copy an eye's white and iris
  together and the pasted iris clips to the pasted white, not the old one.
  Such a copy also leaves the original's clip group, so it can be clipped
  by other meshes without changing the original. A pasted copy takes a new
  `ArtMeshN` ID instead of `<id>_copy`.
- **Clip by's list did not pick**: a click on a mesh in the list took the
  focus off the field first, which read the typed text as an ID, warned
  that no mesh had it and closed the list before the click landed. The
  list now stays open for the click and adds the mesh clicked.
- **Clip by took only mesh IDs**: a typed name (`eye`, or one with spaces
  like `Highlight L T1`) now picks that mesh when the field is left, not
  only when Enter is pressed.
- **Dragging felt wrong with Pen mode on**, pen and mouse alike: it let a
  press drift 14 px before a drag began, so every drag started late. In
  Mesh Edit the point was then missed, or trailed the pointer and its
  texture shifted. Pen mode no longer changes when a drag starts, and
  Mesh Edit grabs the point where the press began, and shows a closed
  hand while a point is held.
- **Mesh Edit showed the edited mesh twice**: its frozen art above the
  dark backdrop and the live mesh under it, which changed with every
  edit. Only the frozen art shows now; meshes clipped to it still follow
  its new shape.
- **Shift+click in the Deformer palette** only reached rows of its own
  kind: from a mesh to a deformer it picked just the deformer. It now
  picks every row of the clicked kind between the two.
- **Temporary Deform Tool**: Perspective has the side handles too, as in
  Cubism, sliding that side along itself; handles are bigger squares,
  grab where the press began, and show a hand cursor.
- **Perspective and Distort move the art as Cubism's do**: evenly, with
  the box's middle at the average of its corners, instead of toward a
  vanishing point. A Perspective corner keeps to the side the drag mostly
  goes along again, its partner mirroring it, and the anchor rides with
  the box.
- **The Solo chip's close mark** showed as an empty box.
- **Undo ended the Temporary Deform Tool.** It stays on now, with a
  fresh box around the art where the undo left it; changing parameters
  still ends it.
- **Mirror Edit did nothing in Mesh Edit.** Dragging a point now moves
  its mirror across the axis the other way (live, one undo step), and
  deleting a point deletes its mirror.
- **Stroke mesh-mapping**: a new line that would redraw a stroke you have
  not confirmed asks first (Replace, Keep both, or Discard the new line),
  so a slip no longer throws it away. Grabbing a control point takes the
  one where the press began. With Maintain current mesh off, the points
  and lines that confirming removes are marked while you draw.
- **Brush circles** (Mesh Edit's eraser, Deform Brush, weight painting)
  could be hidden by the art under them; they now draw on top, with a
  dark edge.
- **Undo after making the texture atlas or re-importing art** put meshes
  back on texture pages that were already gone, so they showed the wrong
  art. Old pages now stay until the model is saved.
- **Texture atlas**: a mesh could show a sliver of its neighbour's art at
  its edge. Each piece is now masked to its own art, with wider gaps.
- **Zooming at the limit** no longer flings the canvas away.
- **Auto connect** keeps every face that holds art and peels slivers off
  concave edges.
- **PSD import**: layer names some programs end with a hidden character
  come through clean, and sibling folders with the same name stay apart
  instead of merging into one part.
- **Inspector notes** wrap inside the panel instead of running past it.
- **A rotation deformer made inside a warp** no longer blows up the art it
  holds: what it holds is carried over through the canvas, so it stays
  where it was, and a rotation deformer wrapped by a new deformer keeps
  its turn.
- **Grabbing a rotation deformer's centre or handle** works with Pen mode
  on (for the mouse too): what a drag grabs is where the press began.
- **After making a deformer** the canvas goes back to the Arrow, so the
  next click edits it instead of opening New Deformer again.
- **Timelapses recorded before 0.6.0 play and export again**: a field
  added to the middle of the model shifted what older steps held, so they
  could not be read ("step 0 could not be read"). They are put right as
  they are read, and new steps are written in a way a later field can
  never shift.
- **After Undo** a selected object the undo took away is let go, so the
  next action never works on one that is gone.
- **Several deformers can be selected at once**, as in Cubism. In the
  Deformer palette Shift+click picks the run between two clicks and
  Ctrl+click adds or removes one; on the canvas Shift+Alt+click adds the
  deformer of the mesh under the pointer. Only top-level ones join: a
  deformer inside another picked one is left out, so a rigged child taken
  in by mistake is never moved or keyed with the group. The pick moves,
  scales and rotates in one box (the art follows live), takes keys
  together, and deletes, locks, hides and re-parents as a group; a new
  deformer made as their parent wraps all of them.
- **The Deformer palette drags like the Parts palette**: drop on the top
  or bottom edge of a row (a line shows) to move beside it, out of a
  deformer and into its parent's level; drop on the middle of a deformer
  (a box shows) to move into it.
- **Rotation deformers take Cubism's keys**: dragging the centre moves the
  deformer with its art (Ctrl+drag moves only the pivot), Ctrl+drag on the
  handle turns the deformer while its art stays, Shift turns in 45 degree
  steps, and Alt+drag makes only the handle longer. The round ring
  around the centre is the scale handle: drag it to enlarge the deformer
  with its art, Ctrl+drag to enlarge the deformer alone.
- **Ctrl+drag moves a warp without what it holds**, as in Cubism: the box
  or its points move, scale or rotate while the art and deformers inside
  stay where they are, to fit a warp after it was made. Works on several
  picked deformers too (a rotation's centre then moves as its pivot).
- **Flip for deformers** (Modeling > Edit Form, or Flip on a deformer's
  right-click menu): rotation deformers flip too, turning the other way and
  mirroring through their Reflect flag, and rotation deformers nested inside
  a flipped deformer stay a true mirror. Several picked objects flip
  together across the middle of the pick; art meshes have the same Flip
  on their right-click menu. Flip Warp Only mirrors a warp's
  grid while what it holds stays put. All have shortcut entries.
- **More on the canvas right-click menu**: on an art mesh, Edit Mesh,
  Rename, Clip by, Copy ID, Create Warp or Rotation Deformer, Select Parent
  Deformer, Flip, Hide, Lock and Delete; with a deformer selected, Rename,
  Flip, Conversion Divisions and Delete; in Mesh Edit, Merge Vertices,
  Delete Points, Auto Connect, Divide into 4, Reset Mesh, Flip and Finish.
- **Merge Vertices** in Mesh Edit, as in Cubism: pick two or more points
  (the ends of two strokes, say) and they become one, at their middle,
  with their edges. Also on a shortcut entry.
- **The canvas right-click menu shows the deformers above** the mesh under
  the pointer as a tree to select from (Shift+click adds to the pick), as
  in Cubism; Settings > Canvas can turn it off.
- **Pen tablet support** (Settings > Appearance > Pen tablet): pen pressure
  can size and weight the Deform Brush, Brush Selection, the glue weight
  brush and the mesh eraser, through a pressure curve and a lightest-touch
  floor, smoothed against jitter, with a meter to test the pen. Pen mode
  gives a pen's double tap longer. Pressure works on Windows and Linux and
  is in for macOS but untested there. On Wayland the pen comes through the
  tablet protocol, as in Krita, so it clicks and drags even where the
  compositor's own fallback drops a pen's clicks (Hyprland 0.56); on X11
  the tablet is read directly (Settings explains access if needed).
- **Boxes over several meshes** move the art live while dragged, like a
  single mesh, instead of only on release.
- **Clip by on several selected meshes** clips all of them, not only one,
  from the canvas pick and the Inspector field alike, as one undo step.

## 0.5.8 (2026-10-24)

The rest of @seoriboi's requests from #29, their round of testing on
Discord, a window for updates, and a few tools brought closer to how
Cubism does them.

### Added

- **Change a warp's conversion divisions after it is made** (#34):
  right-click a warp deformer and choose Conversion Divisions… Every
  keyform's grid is sampled again at the new columns and rows, so what the
  warp holds keeps its shape: exactly when the division gets finer, at the
  points that remain when it gets coarser. Its children need no change.
- **Smooth movement** (#36): dragged points and objects ease after the
  pointer instead of jumping with it, and land where you let go. Turn it
  on in View > Smooth movement; Settings > Canvas sets how much.
- **What's new**: the first start of a new release shows its part of this
  changelog, once (test builds of it don't bring it back). Help > What's New
  and the What's New button in About open it again.
- **Join the Discord**, in Help, About and What's new.
- **A list of the meshes under the cursor**: Ctrl+right-click the canvas,
  as in Cubism, or right-click > Select Layer. Each row shows the mesh's
  own art, big on hover, and the hovered mesh is outlined on the canvas.
- **Drag meshes from the Part palette onto a deformer** in the Deformer
  palette to put them under it; dragging one of several picked meshes
  moves them all. They stay where they are on screen.
- **Batch Reflect…** in the Parameter palette's menu: Reflect on every
  object keyed on the ticked parameters.
- **Motion Mirroring has a shortcut slot** in Settings > Keyboard (no key
  until one is set).

### Changed

- **Updates open a window** instead of the banner on the Home screen. It
  comes up once per launch, wherever you are (never over another dialog
  or in the middle of a drag), with the release's notes and Update now,
  Later (asks again next launch) and Skip this version. Help > Check for
  Updates asks GitHub again.
- **Face standard automesh** now lays a face out the way a hand-built one
  is: the outline about a quarter spacing outside the art, a second ring
  just inside the drawn edge set between the outline points, so the edge
  sits in a thin zigzag strip when a warp turns the head, and an even
  inside at twice the outline spacing instead of two hubs.
- **ffmpeg downloads go to `%LOCALAPPDATA%`** (`~/.local/share` on Linux
  and macOS) instead of the roaming settings folder: 165 MB has no
  business roaming with a Windows profile. A copy an older version put in
  the settings folder is still found.
- **The ffmpeg offer** uses the same window as Settings and About, with a
  close button that hides while ffmpeg downloads.
- **The Warp and Rotation Deformer buttons open the creation dialog** at
  once, as Cubism's do. It follows the selection while it is open, so
  picking what goes inside can come before or after.
- **A click on the canvas picks the mesh whose art is drawn there.**
  Transparent margins, hidden parts and clipped-away areas no longer catch
  it, and a second click on the same spot picks the mesh underneath.
- **Edit Mesh keeps to the selected mesh** when it is under the click, and
  a click where nothing is drawn says to click an art mesh instead of
  opening a mesh you can't see.
- **The Temporary Deform Tool pauses physics** while it is bound (physics
  kept the parameters between keys, so the tool would not start) and says
  in a window why it can't start.
- No more "beta" on releases.

### Fixed

- **Keyboard settings**: a shortcut waiting for its new key stopped every
  other shortcut until a key was pressed, even after Settings was closed.
  It now stops waiting when Settings closes or another page opens.
- **Shortcuts with modifiers** (Ctrl+Shift+S): pressing Ctrl or Shift no
  longer ended the capture. It waits for the key that completes the
  combination and shows the modifiers held so far. Ctrl+C, X and V can be
  bound, and a shifted digit binds as the digit.
- **Reflect** does what Cubism's does: the key values turn around across
  the parameter's range on the selected objects, so a mouth keyed open at
  0 and shut at 1 becomes shut at 0 and open at 1.
- **Reset parameters (Ctrl+1)** left meshes in the old pose while the warp
  lattice showed the new one.
- **Perspective** follows a diagonal drag on both axes instead of keeping
  only the larger one.
- **Edit Mesh's Done** waits for at least three points and a triangle and
  says why; a delete that would leave fewer than three points says so.

## 0.5.7 (2026-10-23)

Fixes and requests from @seoriboi's feedback in #29.

### Added

- **Deformer names apart from their IDs** (#35), as in Cubism. Rename
  Deformer (right-click a deformer) edits both after it is made: the name
  is free text shown in the palette, the ID is what exports and the
  runtime use and must be unique. The inspector lists both. Names are
  saved in `.aom` (older files show the IDs, as before) and come in and
  go out with `.cmo3` projects.

### Fixed

- **Settings are kept on Windows** (#31). The editor looked for its
  settings folder only through `HOME` or the XDG folders, which Windows
  does not set, so nothing set in Settings (or anywhere else that is
  remembered: workspaces, recent files, export folders) survived a
  restart, and no log file was written. Settings now live in
  `%APPDATA%\ayatsuri2d`, the log and thumbnails in
  `%LOCALAPPDATA%\ayatsuri2d`. Linux and macOS keep their folders.
- **Picking a parameter keeps the selected deformer** (#32), mesh or
  part, so keys can be made on one parameter after another without
  selecting the object again. Delete leaves a selected mesh alone until
  the next click outside the parameter list.

### Changed

- **Double-click a row in the Parts or Deformer palette to deselect**
  (#30): nothing stays selected, so no key is made on an object by
  mistake. Selected rows now have an accent bar down their left edge,
  one row or many.
- **Shift keeps a Bezier point or handle level or upright** while it is
  dragged (#33): in the graph editor, on ArtPaths and on a warp
  deformer's Bezier lattice.

## 0.5.6 (2026-10-23)

### Added

- **Cubism Editor projects** (`.cmo3`) open as whole models: art, meshes,
  parts, the deformer tree, parameters in their folders, every keyform,
  clipping, blend modes and physics, with the names the rigger gave things. Built from
  the project files themselves; checked against a project rigged in
  Cubism, deformer for deformer.
- **The C ABI** (`crates/capi`, Apache-2.0): the runtime for anything that
  calls C, with `ayatsuri.h` generated from the Rust source.
  - Loads an `.aom`, or a `.moc3` with the bundle's physics, motion and
    expression JSON files added as bytes. The paint and project parsers are
    left out of the library.
  - Parameters and part opacities go in as arrays by index;
    `ay2d_update` plays motions (scenes and compositions, with crossfades,
    loops, seek, speed and polled events) and expressions, steps physics
    and publishes the result.
  - `ay2d_drawables` hands back every visible mesh back to front as views
    into that result (positions, uvs, triangles, masks, blend flags);
    `ay2d_mesh_geometry` serves masks and GPU hosts, `ay2d_mesh_changes`
    says which meshes moved.
  - Display names, the keys each parameter is rigged at, parents, folders
    and the EyeBlink and LipSync groups for a UI.
  - Values are set and results read from any thread; one thread drives
    the model and a second gets `BUSY`; a render thread draws frame N
    while N + 1 is made.
  - Every call returns a status and a failing one changes nothing; panics
    never cross the boundary. `cargo xtask capi` builds the shared and
    static libraries with symbols stripped, writes the header and runs a
    C host against the result.
- **Cubism Editor project export** (File > Export Model > cmo3): the model
  goes out as a `.cmo3` the way the Editor saves one. Each mesh's art is
  cut from the texture back into a layer of one layered image and packed
  into fresh atlases the uvs point into; parts, the deformer tree,
  parameters in their folders, every keyform in its parent's space,
  clipping and physics follow. Animations and sound are not part of a
  project and stay with the motion export. Before a project is written it
  passes a strict reading: every reference resolves to an object of the
  right class, every list and array holds what its count says, and each
  object has the fields, value types and attributes a project saved by
  the Editor gives it. Written from project files alone and checked by
  reading the result back.
- **Clip Studio Paint files** (`.clip`) open, import and re-import the way
  PSD and Krita files do: folders become parts, every drawn layer becomes
  a mesh with its mask applied, paper and adjustment layers are left out.
  Vector, fill, gradient and text layers come in as Clip Studio draws
  them. The reader was built from the files themselves and treats them as
  hostile input, like every other format.
- **Mirror Edit** (View > Mirror Edit, Ctrl+Shift+M): moving points in
  Mesh Edit, on a warp grid or on selected meshes also moves their
  mirror across the vertical axis, flipped. The axis is the vertical
  guide line nearest the centre, else the canvas centre, and shows as a
  dashed line while the mode is on.
- **Texture Atlas** (Modeling > Texture Atlas…, or Edit atlas… in the
  Texture palette): the pages laid out with every mesh's piece drawn from
  its own pixels. Drag pieces around a page or onto another page's tab,
  add and delete pages, pick a page size from 1024 to 8192, and **Auto
  layout** packs everything onto as few pages as fit (pieces larger than
  a page scale down when asked). Apply rewrites the pixels and every uv
  in one undo step; the model draws exactly as before.
- **Texture memory stays bounded.** A model's texture pages no longer go
  to the GPU whole at load: each page keeps a small proxy there, and the
  full page streams in from its PNG on a worker thread when a visible
  mesh draws it at a zoom the proxy can't carry, then leaves again after
  five seconds unused, after ten seconds idle or minimised, or when the
  budget (Settings > Performance > Texture memory, 512 MB by default) is
  full. A model with more texture than fits still opens; the pages past
  the budget draw from their proxies. Load keeps one decoded page in RAM
  at a time instead of all of them. Model Statistics shows what is
  resident. `cargo xtask soak <model.aom> [seconds]` runs the evaluation,
  undo, decode and physics paths headless and fails if memory grows.
- **The Timeline is a dope sheet in the After Effects layout.** A column
  of names on the left: the scene, the parameter folders with their
  parameters (every one, or only the animated ones), and the parts with
  an opacity curve. Each row has a value that drags or types, and
  previous key, key here, next key buttons; the key button fills when the
  playhead sits on a key and adds or removes one. Keys in the lanes are
  drawn by interpolation (a diamond for auto smooth and
  linear, a square for a step, an hourglass for a bezier); they select,
  Shift-select, box select, drag by whole frames with Shift snapping to
  other keys and the playhead, Ctrl-click to flip linear and auto, and
  right-click for the interpolation, select the row or delete. A folder
  row sums up its children's keys and drags them together. A frame
  ruler scrubs, Alt with the wheel zooms at the pointer (a slider in the
  footer too), and the work area bar under the ruler bounds playback:
  drag its handles, or press Shift+B and Shift+N to put its ends at the
  playhead.
  The scene row's bar drags to change the length. S keys the selected
  parameter, Alt with an arrow nudges the selected keys a frame (ten
  with Shift), Delete removes them and Ctrl+Alt+A takes them all; every
  Timeline key sits in Settings > Keyboard, under Animation, and can be
  rebound, and none of the defaults clashes with an editor binding. `Animation > Edit Animation Details…` edits the name,
  frame rate, length in seconds and loop, and inserts or removes frames
  at the playhead. Space (a tap, not a pan) or Enter plays and pauses.
  Key edits have
  their own undo, one step per drag, ahead of the model's history while
  the Animation workspace is up. The chart button opens a **graph
  editor** in place of the lanes: the value curves of the selected keys'
  parameters (else the selected parameter, else every animated curve)
  over a fitted axis with a grid, square keys that drag in time and
  value, handles on every selected key (a drag turns the segment into a
  bezier; the other handle swings with it unless Alt is held), and pills
  for the interpolation. Auto smooth
  keys draw as diamonds, like Live2D; a hold is a square and a free
  bezier an hourglass. The top row folds everything under it.
- **Compositions.** `Animation > New Composition…` makes a timeline of
  layers, the way After Effects nests comps: each layer plays a stretch
  of a scene (or another composition) from a start time, at a speed,
  faded in and out, and mixes over the layers beneath it by its weight.
  The Timeline shows a composition as bars: slide one, trim either end
  (Shift snaps to other layers and the playhead), drag the square at a
  top corner inward for a fade in or out, right-click it for fades,
  speed, split at the playhead, order, duplicate or delete, and
  double-click it to open its scene (a button leads back), and drag its
  name up or down the list to reorder the stack. `[` and `]`
  put a layer's start or end at the playhead, `Shift+D` doubles it,
  `Ctrl+Shift+D` cuts it there. A layer twirls open to show its scene's
  keys where they land. Play, the Render window and the model export
  all take compositions: export bakes one into a motion with a key on
  every frame. Compositions ride in the `.aom`; older builds ignore them.
  An opened layer's keys edit in place: select, drag, key and jump on
  them as in a scene, and the edit lands in the scene through the
  layer's start, in point and speed. Insert and Remove frame cut a layer
  that spans the playhead and move its tail, as a ripple should.
- **Sound in compositions.** Add layer (or `File > Import Audio…`) takes
  a WAV, MP3, FLAC or Ogg file. It draws its waveform across its bar, plays through the system
  output while the composition plays (from the playhead, stopped with
  it), and the Render window mixes every sound layer down and hands it to
  ffmpeg beside the frames, so MP4, WebM and MOV come out with sound. The
  file rides by path, relative to the `.aom`. On Linux the sound goes to
  PipeWire (or PulseAudio) over its own protocol, in pure Rust, so
  Bluetooth and virtual outputs show up and an underrun does not kill the
  stream; cpal is the fallback and the path on Windows and macOS.
  **Settings > Audio** picks the output device, the volume and the buffer
  size, with a test tone. The **Audio Mixer** palette is laid out like a
  video editor's: per sound layer a dB scale, a fader (to +6 dB), live
  level meters (two bars for stereo, with a held peak), the level read
  out, mute, solo and a pan knob, and the name in a box; a gutter drags
  a strip down to just its meters; a main-out bus shows the editor's
  level and the device it goes to. Level, mute, solo, pan and fade
  changes reach the sound playing in place, eased over a few
  milliseconds, so nothing clicks. A stereo file twirls open on the
  timeline into its left and right channels. Layer rows are taller, a bar's name sits on a fade
  of the layer's colour so it reads over a waveform, and a square at
  either top corner drags inward for a fade in or out.
- **Expression palette** (Window > Expression; a tab beside the Timeline
  in the Animation workspace): the model's exp3 expressions, listed
  across the palette's full width. The + makes an empty one; Add
  parameter opens a list to filter and pick from, with a slider and a
  value box, and Set from pose fills one from every parameter moved off
  its default. Each parameter row drags its value with Add, Multiply or
  Overwrite, fades are optional, and the model shows the expression as
  its values change.
- **Skinning** (Modeling > Skinning > Use Deform Path for Skinning), as
  in Cubism: draw a deform path on a long mesh from root to tip and it
  becomes a chain of rotation deformers, one per path point but the tip,
  each the child of the last. The mesh is cut into a piece per deformer
  midway between them, the pieces are glued at the cuts so they bend as
  one, and every deformer gets a parameter (-45 to 45) in a folder named
  after the mesh. The original mesh is hidden and kept. It is all plain
  deformers, glue and parameters, so it exports to moc3 for any version.
- **Skinning onto rotation deformers you placed** (Modeling > Skinning >
  Skinning…) and **Generate Parameters for Rotation Deformers…**, Cubism's
  other way in: tick the rotation deformers along a mesh, root first, and
  the mesh is cut midway between them and glued, each piece under its
  deformer; then give each deformer an angle parameter (-30 to 30 by
  default) in a Rotation folder.
- **Temporary Deform Tool** (Modeling > Temporary Deform Tool), as in
  Cubism: throwaway control points around the selected meshes or warp
  deformer, gone once the tool is released. Enlarge/Reduce, Rotation, Free
  Transform, Perspective and Distort put a box around the art, Temporary
  Warp Deformation a grid (columns and rows in Tool Details), Temporary
  Path Deformation a path you click out. Drag a control point to deform,
  Ctrl+drag to move the point only, Shift+drag to move straight; the
  anchor is the centre for Rotation and Enlarge/Reduce. Each drag lands on
  the current keyform as one undo step; the green check in the view, Unbind
  or Esc lets go (#14).
- **Blend modes from Cubism 5.3**: a mesh's colour blend can be Add,
  Add (Glow), Darken, Multiply, Color Burn, Linear Burn, Lighten, Screen,
  Color Dodge, Overlay, Soft Light, Hard Light, Linear Light, Hue or
  Color, besides Normal and the two older Add and Multiply, and its alpha
  blend Over, Atop, Out, Conjoint or Disjoint (Properties > Blend mode,
  Alpha blend). The canvas, Render exports and thumbnails draw them; PSD,
  Krita and Clip Studio layers and Cubism projects bring theirs in; moc3
  5.3 keeps them, and an export to an older version draws each with the
  nearest of Normal, Add and Multiply and says so. The C ABI reports them
  through `ay2d_mesh_blend`.
- **Timeline context menus**: right-click a row name. The scene row edits
  the details, adds a parameter track, keys the selected parameter,
  selects every key, sets the work area, inserts or removes a frame and
  makes scenes and compositions; folders fold, key, select or delete
  their keys; parameter and part rows key, remove, step, select,
  re-interpolate, delete and reset; a composition's rows add scene and
  composition layers and import audio.
- **Website** button in About, beside GitHub, opens ayatsuri-2d.org.
- **Physics playlists** (Physics Settings > Playlist): groups of scenes
  played top to bottom with a crossfade, a group's scenes at once, each
  overwriting or adding at a weight, so the physics can be watched
  against real motion. The bar picks, plays, loops and sets the fade, the
  Playlist menu makes and deletes them, and they ride in the `.aom`.
- **Export Animation** and **Export Timelapse** open the new **Render**
  window: formats down the left (GIF, PNG sequence, MP4, WebM, MOV),
  settings in the middle (scene, an expression on top, work area, frame
  rate, width, transparent background, folder), a preview and a render
  queue on the right. Frames render on a worker thread; GIF and PNG are
  built in, the video formats stream to ffmpeg when it is on PATH and the
  window says so when it isn't. Physics runs during an animation render
  when it is on in the editor. The preview is a player: a transport bar
  with start, play, end, a scrubber, timecode, loop and a speed for the
  timelapse, and a full-screen view; it sizes to the window, frames come
  from a worker thread so playback stays smooth, and Space and the arrow
  keys work over it. Beside it an
  animation lists the parameters the scene drives with their live values,
  and a timelapse lists what each step changed (meshes, deformers,
  parameters, parts, physics) and draws it over the frame: edited meshes
  in orange, new ones in green, warp grids and rotation pivots. A timelapse
  plays as the edits were made: between steps the model is blended, so a
  dragged point eases from where it was to where it went and a new mesh
  fades in, at a chosen number of steps per second (6 by default) in both
  the player and the export. Each step is posed at the parameters the edit
  was made on, so an eye moved at X 1, Y 1 is seen moving there, and the
  panel says where. Steps that were undone are left out, the undo with
  them; a redo plays once. Frames are drawn at twice the size and averaged
  down, in bands across every core, so edges are smooth in the video and
  in the paused preview and a tall canvas renders in a fraction of the
  time; art is sampled bilinearly, so it is never blocky. The preview
  draws with the full art once the pages are decoded. In full screen the
  player and its panel sit together in the middle with a wider panel. A
  render that fails says why, with ffmpeg's own words for a video, and
  every outcome goes to the log. Frames are drawn by the GPU (**Draw
  with**): the viewport's renderer draws each one off screen with MSAA
  and the pixels are read back, so the processor only encodes, with
  ffmpeg held to half the cores. Without a usable GPU, or with CPU
  chosen, frames are drawn on the processor, with **Smooth edges** to
  turn the supersampling off when that is too slow. The queue is a list
  of cards: name and format, a bar with frames done and the time left,
  a stop button while a job runs, how it ended, and a button to open the
  folder; it keeps going with the window closed and is there when it
  opens again. With the eye on, a timelapse video carries the change
  marks the player shows, drawn into each frame. The window remembers
  its folder, format and settings between sessions, as the moc3 and
  image exports remember their folder, and every file dialog opens
  there.
- **Export Model** replaces Export Image and Export as moc3: one window
  with moc3, cmo3 and Image tabs. Image exports PNG or JPEG at
  any width, transparent or on white, of the model as it stands.
- **Project** replaces Model Info, and New Model is New Project. Both
  carry a **Record timelapse** switch saved with the project; Settings
  keeps the default for new ones.
- **Timelapse**: every step of building a model (each edit, undo and redo)
  is kept in a small `.timelapse` file beside it, as compressed changes.
  Window > Timelapse plays it back with a scrubber and exports PNG frames
  and a GIF, plus an MP4 when ffmpeg is installed. Turn it off in
  Settings > General. Each step names the state it was recorded on, so
  two copies of the app writing one project keep their own chains and a
  file opened again after a save carries on from where it was; the
  timelapse plays the chain the file ends on.
- **ArtPath**: draw Bezier paths on the canvas (click for a corner, drag
  for a smooth point) with a stroke and an optional fill. Each becomes an
  ordinary ArtMesh, so it clips, sits under deformers, takes keys and
  exports to moc3. Select one with the ArtPath tool to edit its points.
- **Clip with a path**: Clip meshes with this path, then click meshes on
  the canvas (Alt+click or Inverted for an inverted mask). A path used as a
  mask turns **Mask only**: it still clips but doesn't draw.
- **Eyedropper** for ArtPath colours, picked from the art itself.
- **Deform Brush**: push the selected meshes' points, or a warp's grid,
  along the stroke, with size, strength and hardness. Live, one undo step.
- **Guide lines**, as in Cubism: right-click the canvas > Guide Line to
  add horizontal or vertical lines at the click, in the center or at the
  selected vertex, or drag them out of the rulers. View > Guide Line has
  the settings window (type, position, colour, memo per line), a rulers
  toggle and snapping: moving vertices land on guide lines, which turn
  green. Saved with the model.
- The Show menu is now called **View**.
- **Several selected meshes edit as one**: one box moves, scales and
  rotates them all (#8).
- The update banner and About show **What's new** for the release on
  offer: its changelog, folded away until opened.
- The Clip by list has a search box and lists ArtPaths first.
- **Key dots tell keys apart**: keys mirrored across the default share a
  colour (the default key is white), so Motion Mirroring's pairs match up.
  Their outline shows the selection, as in Cubism: green when every
  selected object has the key, yellow when only some do, a red border on
  the key the slider sits on, and a red glow on the key Motion Mirroring
  just wrote to. **Right-click near a key** and the slider sticks to its
  exact value.
- **Canvas colour** (Settings > Appearance > Canvas): the page under the
  art can be any colour, with grey quick picks for long sessions.
- **Shortcuts for the Temporary Deform Tool** in Settings > Keyboard: one
  per method and one to deselect it, not set until you pick keys, as in
  Cubism. The Built in list now has right-click to put a slider on a key.
- **Extended interpolation** (Parameter palette > Extended Interpolation…,
  or Modeling > Parameter), as in Cubism: keyforms blend along a curve
  instead of a straight line, so a sway made of turned keys keeps its size.
  Ellipse (with Scale) or SNS, on the selected objects, with three keys or
  more. A moc3 or cmo3 export adds Points keys between each pair so other
  apps follow the curve; keys added on a curved parameter take the curve's
  shape (#21).
- **Colour picker** for every label colour (parameters, folders, keys): a
  palette of presets, and a colour-wheel tile that opens the same colour
  picker as Settings, in a small window. A folder's colour now fills its
  whole header, as in Cubism; parameters keep the thin stripe, with their
  names set clear of it.
- **Key colours**: right-click the key the slider sits on for Key color, to
  tell keys apart; saved with the model (#19).
- **Shift+drag moves straight**, horizontally, vertically or at 45°, for
  mesh points, warp points and boxes, and the Temporary Deform Tool's
  points (#15).
- **ffmpeg installs itself**: MP4, WebM and MOV no longer need ffmpeg on
  PATH. When none is found, the editor asks at start and the Render window
  offers **Install ffmpeg**; the Windows installer and the Linux
  `install.sh` offer it too. It comes from its builders (BtbN's GitHub
  builds on Windows, martin-riedl.de on Linux and macOS), is checked
  against their published checksum, and stays with your settings: no admin
  rights, nothing added to PATH. An ffmpeg already on PATH is used first;
  **Offer ffmpeg** under Settings > Updates turns the question off.
- **Render sound**: the Render window's player plays a composition's
  sound, and a **Sound** row sets whether the mix goes into the video and
  its bitrate (AAC for MP4, Opus for WebM, 96 to 320 kbps; MOV keeps it
  uncompressed).
- **Downloads show their progress**: the ffmpeg download and Update now
  draw the Render queue's bar, with megabytes, time left and a percentage.
- **Copy, cut and paste art meshes**: Ctrl+C, Ctrl+X and Ctrl+V (and
  Edit > Cut, Copy, Paste outside Mesh Edit) carry the selected meshes with
  every keyform. A copy lands right above its original as "<name> copy",
  and a cut and paste is a move. They paste into another project too:
  parameters are matched by ID (a missing one is created with the same
  range), parents by ID, and the artwork comes along as a texture page of
  its own.
- **Reorder parameters by dragging**: drag a parameter's name onto another
  to put it before it, onto a folder header to move it in, or below the
  last row to send it to the end; drag a folder by its header. Parameters
  picked with Ctrl move together.
- **Face standard** in Automatic mesh: a face laid out the way riggers
  build one, two rings along the edge and two hubs on the centre line. The
  presets are now a dropdown, which reads Custom once a number is edited.
- **Mirror Edit** can be switched from Mesh Edit's own panel, and the main
  tool strip greys out in Mesh Edit to point at that panel.
- **Faster playback.** A deformer or mesh whose keyforms blend the same
  as last frame, under a parent that did not move, keeps its points
  instead of making them again, and warp deformers carry points faster.
  What is drawn is the same to the bit.
- Every new string of this release is in all six languages.

### Fixed

- A right-click on a parameter slider, the 2D pad or a mixer fader no
  longer moves it, so Reflect, Delete Keyform and Motion Mirroring act on
  the key the slider was on. Delete Keyform says why when it finds nothing.
- Motion Mirroring pairs each point of a mesh with the point across its
  middle, so a turn mirrors into a true mirror image.
- API > API Settings… opens the API tab and File > Keyboard Shortcuts…
  the Keyboard tab; both opened the tab before it.
- Ctrl+V pastes points copied in Mesh Edit; it did nothing, since the
  system clipboard was empty.
- Interface wording: the Keyboard tab names New project and Export model as
  the menus do and shows [ and ] for the bracket keys; the Guide Line menus
  and the workspace dropdown are in Title Case; Settings > Audio's heading
  is in capitals; and the Timeline, Render window and File menu say
  animation where they said scene.

- A middle-button drag only pans the view; it used to move the mesh or
  points under the pointer as well.
- The Select tool is called Arrow, as its shortcut always said.
- Layers from PSD, Krita and Clip Studio files keep their blend mode on
  import: Multiply and Add (Linear Dodge) as the modes every moc3 has, the
  rest as Cubism 5.3's; Vivid Light becomes Linear Light, the nearest, and
  a mode with nothing close is drawn normal with a note in the log.
- Re-import PSD applies each layer's blend mode to the mesh it updates;
  it used to keep the mesh's old mode, so a layer set to Multiply after
  the first import stayed Normal.
- The workspace picker in the toolbar is a dropdown styled like the menu
  bar's menus, with the open workspace in the accent colour.
- Cubism 4 projects open: their archive table has no tag list (a raw
  all-ones count) and their deformers carry no original shape, both of
  which the .cmo3 importer refused.

- Discord Rich Presence shows the app's picture under any Application ID:
  the image is fetched from ayatsuri-2d.org instead of an uploaded asset.
- Running out of video memory no longer crashes the editor (and no longer
  crashes it again every frame); the canvas says so instead (#3).
- Re-import PSD no longer piles up texture pages: pages no mesh uses are
  dropped after a re-import and when a model opens (#4).
- Mesh Edit holds one full-size texture page at a time instead of keeping
  every page it showed (#5).
- No CPU use while nothing moves with Follow or Physics on (#6).
- The editor sleeps fully at rest again: the Parts and Deformer palettes
  no longer redraw every frame waiting for previews of rows scrolled out
  of view, the API server waits for a connection instead of checking
  twenty times a second, and the sound output closes when playback stops
  instead of streaming silence.
- The physics pendulum preview's cross sits on the pendulum's root and
  turns with the group's angle inputs as they move, with the angle shown
  beside it, as in Cubism.
- The Physics page no longer has a Help menu linking to Cubism's manual;
  Ayatsuri2D's own manual comes later.
- The Texture Atlas page zooms (scroll or pinch around the pointer, the
  zoom buttons, Fit or a double-click to see the whole page) and pans
  (drag empty space, or the middle button anywhere).
- The Texture Atlas, Render, Timelapse and Guide Line Settings windows
  use the same frame as every other dialog (title strip to move it, the
  same close button) and can be resized from the corner.
- An idle or minimised window gives its full-size textures back after
  ten seconds again; nothing woke the editor to do it, and a minimised
  window never passed the drop to the GPU.
- Ctrl+click toggles a mesh in and out of the selection in the Parts
  palette, the Deformer palette (which gets multi-select) and on the
  canvas (#7).
- Every brush sizes the same way: B + drag, or [ and ] (#9).
- Warp Bezier handles stay as you leave them instead of springing back
  to a third of the span, and are saved with the model (#10).
- Undo history is capped by memory (256 MB) as well as by steps, so big
  rigs can't fill RAM with undo.

### Contributing

- **CONTRIBUTING.md** and a **code of conduct** are in the repository: how
  to report bugs (and security problems, privately), ask for features,
  try test builds, fix translations and send code, plus the rules the code
  keeps. Contributions must be your own work: pull requests, issues and
  comments written with AI tools are not accepted.

### Thanks

- **[@seoriboi](https://github.com/seoriboi)** asked for the Temporary
  Deform Tool (#14), tried the test builds on Windows before release, and
  sent the feedback that became #15 to #21: Shift moving straight,
  middle-button panning, keys you can tell apart, right-click onto a key,
  key colours, the canvas colour and extended interpolation. Thank you!

## 0.5.5 (2026-10-14)

### Added

- **Re-import PSD** (File > Re-import PSD…): an updated PSD's layers find
  their meshes by folder and name and swap in the new art; the rig stays
  exactly as it is. Layers and meshes that don't match are listed, and one
  undo puts the old art back.
- **Interface languages**: Afrikaans, Dutch, Japanese, Korean and
  Simplified Chinese besides English, in Settings > General > Language
  (follows the system by default). The translations were made with tools
  (AI and machine translation such as Google Translate), so corrections
  are welcome. Each language is one JSON file in `assets/i18n`; a file of
  the same name in the config folder's `i18n` directory overrides it or
  adds a new language without a rebuild. Chinese, Japanese and Korean use
  the system's fonts.
- **Updates**: the launcher asks GitHub for a newer release while the
  splash shows, the home screen shows a banner, and About has Check for
  updates. **Update now** downloads the release for your install, checks
  it against the release's SHA256SUMS.txt, puts it in place (the AppImage,
  the Linux tarball install, or the Windows installer run quietly) and
  Restart now starts it. Package-manager installs, the portable zip and
  macOS get the release page instead. Turn the check off in Settings >
  General.
- **Search** in the Parts and Deformer palettes.
- **Multi-select in the Parts palette**: Ctrl+click and Shift+click for
  parts and meshes; Hide/Show acts on the whole pick.
- Hovering a Parts row outlines its meshes on the canvas, and a mesh row
  shows its art enlarged.
- Deform paths show under their mesh in the Deformer palette, with edit
  and delete.

### Changed

- Add keys, Delete key and Opacity act on **every selected mesh**.
- A deformer created over pieces under different deformers goes under
  their shared parent and wraps their branches, so a toggle warp can sit
  above several physics warps.
- Deleting a parameter that is still used asks to unbind it everywhere,
  keeping each object's default shape, as one undo step.
- Exporting to a folder that already has a model asks to overwrite, then
  replaces exactly the files the old model listed; VTube Studio's settings
  and other files stay.
- Turning Physics off returns physics-driven parameters to rest, so they
  sit on their keys for editing.
- Parameter value boxes line up in one column.
- README: system requirements measured on 2 cores and integrated graphics.
- README: new Mesh Edit and rigging screenshots, with art by マパ\*MAPA
  ([pixiv](https://www.pixiv.net/users/99163365)), used with permission.
  Thank you!

## 0.5.4 (2026-10-13)

### Fixed

- **Clipped layers no longer flicker, and nothing hides behind a sibling
  it should cover.** Draw orders are now treated as whole numbers, as in
  Cubism. A keyform blend that landed on 500.00003 drew a mesh above every
  other mesh at 500 (an eye white covering its irises, say), and physics
  nudging it either side of 500 made clipped layers flicker frame to frame.

### Changed

- New README with screenshots of a rigged model, Mesh Edit, warp
  deformers, the Physics page, the timeline and the home screen.
- Ko-fi and Buy Me a Coffee links, and a Sponsor button on the repository.

## 0.5.3 (2026-10-12)

### Added

- **Import PSD into an open model.** File > Import PSD… adds a Photoshop
  or Krita file's folders and layers to the model you have open, as new
  parts and meshes on new texture pages. Start from File > New Model and
  import your art, or bring in more art later. A model with no art yet
  takes the file's canvas; otherwise layers line up from the top-left.
  Models opened from a moc3 get the new meshes in their draw order.
  Names, animations, expressions and parameter folders stay, and one
  undo takes the import back out.
- **Lasso select, copy and paste for mesh points.** Mesh Edit has a Lasso
  select mode: drag around points (Shift adds, click picks one). Ctrl+C
  copies them with the faces between them, and Ctrl+V pastes them into
  the mesh being edited at the same canvas spots. Points landing on
  existing ones merge into them, so two meshes line up for glue. New
  points take the art under them and follow the mesh in every pose.
  Delete removes the picked points. Edit > Copy and Paste work too.

### Changed

- The Edit Mesh popup now shows the same controls as Tool Details' mesh
  section, so both always match.
- The Lasso in Tool Details now works (it was a placeholder), and the
  unbuilt "Add more vertices" paint button is gone.

## 0.5.2 (2026-10-12)

### Added

- **Delete art meshes.** Right-click a mesh in the Parts or Deformer
  palette and choose Delete Art Mesh, or press Delete with the Arrow tool.
  A multi-selection goes together. Glues on the mesh are removed and other
  meshes stop clipping by it. One undo step brings it back with its name.
- **Opacity for meshes and deformers.** Properties has an Opacity slider
  that sets the keyform the parameters sit on, as in Cubism: put the
  parameters on a key, set the opacity, and the runtime fades between keys.
  The art fades live while dragging. A deformer's opacity fades everything
  under it. Exported to moc3.
- **Clipping mask picker.** Properties shows the masks as chips (click one
  to remove it), Pick on canvas to click the mask mesh (Shift+click for
  several, Esc ends), and a + list. Clip by… is also in the palette menus.

### Fixed

- **Reflect** now works like Cubism's: it mirrors the key under the slider
  into the opposite key, after asking before it overwrites that keyform.
  It used to swap the end keys silently.
- The part opacity slider snapped back to 0% or 100%. It now holds any
  value. It is labelled View opacity: moc3 parts have no opacity, so it is
  not saved or exported. To fade a part by a parameter, key the Opacity of
  a deformer that holds it.

## 0.5.1 (2026-10-12)

The first public build of Ayatsuri2D: a free, open-source 2D rigging editor
that reads and writes Live2D Cubism models. It is a beta. Save often, and
please report anything that breaks.

### Downloads

| System  | File | Notes |
|---------|------|-------|
| Windows | `ayatsuri2d-0.5.1-windows-x64-setup.exe` | Installer: Start Menu entry, optional desktop shortcut and `.aom` association |
| Windows | `ayatsuri2d-0.5.1-windows-x64.zip` | Portable, unzip and run `ayatsuri-launcher.exe` |
| macOS   | `ayatsuri2d-0.5.1-macos-universal.dmg` | Apple Silicon and Intel, macOS 11 or later. Not notarized: the first time, right-click the app and choose Open |
| Linux   | `.AppImage` | Any distro, mark it executable and run |
| Linux   | `.deb` / `.rpm` | Debian, Ubuntu, Mint / Fedora, openSUSE |
| Linux   | `.tar.gz` | Run `./install.sh` (per user, or `--prefix`, `--uninstall`) |

`SHA256SUMS.txt` holds the checksum of every file.

### Models in and out

- Open Cubism models (`.model3.json` bundles and `.moc3` 3.0 to 5.3) with
  their textures, physics, display info, motions and expressions.
- Open Photoshop and Krita documents as new models: groups become parts,
  layers become meshes packed into texture atlases, clipping becomes masks.
- Save as `.aom`, Ayatsuri's own open model format.
- Export as moc3 with the full bundle: `.moc3`, `model3.json`, `physics3.json`,
  `cdi3.json`, textures, one `motion3.json` per animation and one `exp3.json`
  per expression. Exports load in VTube Studio and OpenVT.
  - Versions 3.0 (with a warning), 3.3, 4.0, 4.2, 5.0 and 5.3. The default is 5.0. 5.3 does not
    open in VTube Studio or OpenVT yet (their Cubism Core stops at 5.0),
    and the export dialog says so.
  - EyeBlink and LipSync groups are kept, or filled from the standard
    parameters when a model has none.

### Modeling

- Mesh editing: add points anywhere, auto connect, connect and cut edges,
  erase brush, 4-division and reset, auto mesh that follows the artwork
  outline (Standard, Deform and Light presets).
- In Mesh Edit the art stays still: points slide over the texture instead
  of stretching it.
- Glue: bind overlapping points of two meshes, weight brush, glue tags.
- Warp deformers with grid points, the Cubism box (move, scale, rotate),
  Bezier control points and edit levels 1, 2 and 3.
- Rotation deformers. Dragging the centre moves the pivot, not the mesh.
- Deform paths, lasso and marquee point picking, brush selection with
  per-point weights.
- Deformer palette: right-click to create, rename, delete and select
  children. Drag a row onto another to re-parent it; the art does not move.
  Deleting a deformer keeps what it held in place.
- Every drag lands exactly where you let go, and the art follows the drag
  live (meshes, warp grids, Bezier handles and rotation).
- Shift or Ctrl+click to multi-select meshes.

### Parameters, physics and animation

- Parameter palette with folders, Cubism's menus, four-corner forms,
  motion mirroring, parameter pads, and multi-select (Ctrl+click,
  Shift+click a range) for grouping.
- Physics Settings page laid out like Cubism's, live pendulum preview that
  follows the real parameters, panel sizes remembered.
- Animation scenes with curves: auto smooth, linear, stepped, inverse
  stepped and free Bezier keys, events and fades. `motion3.json` reads and
  writes exactly (tested key-for-key on real Cubism motions).
- Expressions: `exp3.json` read and write with Add, Multiply and Overwrite.

### Ayatsuri API

- Cubism Editor's External Application Integration API on a port you set
  (default 22033), so apps made for Cubism Editor connect unchanged.
  VTube Studio's parameter sync works with it.
- The API menu turns it on and off, and the API window shows connected
  apps, the parameters they drive and a live message log. Apps must be
  allowed before they can drive anything; localhost only unless you open
  it to the network in Settings.

### The app

- Launcher with a particle splash in your primary colour (can be skipped
  or turned off).
- Settings: General, Appearance (theme, primary colour with alpha, scale,
  text size, density, corners, reduce motion, canvas and overlays),
  Performance, Keyboard (30 rebindable shortcuts with Cubism defaults) and
  API.
- Home screen with recent models and a right-click menu (open, show in
  folder, rename, duplicate, copy path, remove).
- About window with full open-source credits for every bundled crate.
- Crash safety: a crash undoes the edit it interrupted, saves a recovery
  copy and writes a full log. Autosave every two minutes. On the next
  start, Recover Unsaved Work offers anything left behind.
- File dialogs never freeze the window.
- Discord Rich Presence (optional).

### Known limits

- Builds are not signed by Apple or Microsoft, so macOS asks once (right
  click, Open) and Windows SmartScreen may warn ("More info", "Run anyway").
- Not yet built: the art path brush, texture atlas editor, skinning,
  model templates, the temporary deform tool, an expression editor, and
  the full timeline (curve editor, graph view).
- Art meshes cannot be deleted yet, and mesh opacity cannot be keyed to
  parameters (the part opacity slider only changes the view). Clipping is
  set by typing mesh IDs into Clip by in Properties.
- Dragging a weighted selection across several meshes at once is not
  supported yet.
