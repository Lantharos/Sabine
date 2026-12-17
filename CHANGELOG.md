# Unreleased

- Fix a Linux startup crash when the first frame arrived while Sabine was opening its Vulkan device.
- On Kestrel, glass comes in three materials. Maris is now the acrylic look that blurs what is
  behind a window wider in the lightness of the surface colour, Niko and `BackdropPreference::Niko`
  are gone, and Rina is clear or frosted as people chose. Pages still draw no tint over Maris and a
  light one over Rina.

# Sabine 0.127

- Apps build on Windows and macOS again. Sabine took `dpi` from winit through a patch that apps
  don't inherit, so they got a second copy whose types didn't match winit's.

# Sabine 0.126

- Linux windows talk to the Wayland compositor directly instead of through winit, and a window
  whose compositor restarts reconnects to the new one instead of closing.
- Fix input method candidate windows on Linux showing in a corner of the screen instead of next to
  the caret on mutter-based desktops.
- Apps describe themselves in `App.toml` instead of `Sabine.toml`. Keys only Sabine reads move into
  `[sabine]` (`version`, `shared_runtime`, `standalone`) and `[web]`, and `THERMAL_ENV` replaces
  `SABINE_ENV`.
- Command types are named for commands rather than the bridge: `BridgeCommand`, `BridgeError`,
  `BridgeResponse`, `BridgeResult` and `BridgeEvent` are now `CommandRequest`, `CommandError`,
  `CommandResponse`, `CommandResult` and `AppEvent`.
- `SurfaceDmabuf` takes `y_inverted` for dma-bufs stored bottom row first, such as GL textures,
  and the desktop shows them the right way up without a copy.
- On Wayland, blur, opaque and input regions set after a window first shows reach the desktop with
  its next frame. Before, they waited until the window's backdrop changed, so a see-through window
  that kept the same size showed what's behind it unblurred.
- Fix Linux windows sometimes showing an empty, black page right after opening until the pointer
  moved over them. A page that stops painting is now settled from a frame Chromium paints for it,
  not from a buffer Chromium had already reused.

# Sabine 0.125

- `installed_system_compatibility` tells stores and app managers which app builds the Sabine on
  the machine runs, so they can offer only releases it accepts.

# Sabine 0.124

- A native surface takes the pointer only where the page's own hit testing lands on it, so dialogs,
  menus, popovers and tooltips the page shows over a surface stay clickable while it keeps showing
  live frames beneath them. A press on a surface keeps the pointer with it until the button goes
  up.
- An app that lets go of a native surface, or a window that closes while its app still holds one,
  no longer ends the window's connection to the desktop and with it every other native surface.
- Apps run on the newest runtime on the machine, wherever it is installed, instead of an older one
  in the user's folder ahead of a newer system-wide one.
- `sabine runtime remove` says which processes still run on a runtime it keeps, instead of saying
  the runtime wasn't found.

# Sabine 0.123

- Native surfaces show frames an app's Rust code makes, from dma-bufs or shared memory, beneath
  the page on Linux without copying them, paced by the desktop's frame callbacks and with explicit
  sync where the desktop offers it. Pages place them with `NativeSurface`, and apps claim them
  with `SabineProcessHandle::native_surface`.
- Native surfaces can take the keyboard as evdev key codes, lock the pointer with unaccelerated
  motion, and receive the desktop's own shortcuts while they have the keyboard.
- `examples/sabine-surface` animates a native surface from GBM dma-bufs, with explicit sync, or
  from a memfd.

# Sabine 0.122

- `.screen_share(width, height)` grows a window on larger screens again, up to `.max_size`.
- Windows bundles can ship their own helper programs among their resources; release checks look
  only at the app's executable.
- Signing a Windows bundle leaves programs and libraries their makers already signed as they are.

# Sabine 0.121

- Windows compose their page, popups, guests, native video, backdrop and chrome directly in the
  desktop's own compositor — Wayland subsurfaces on Linux, DirectComposition swapchains on Windows,
  and Core Animation layers on macOS — with no `wgpu` renderer in the window host.
- Every window an app opens runs inside one shared window-host process instead of spawning a new
  process per window, sharing the event loop, display connection, theme and display watchers, font
  system and stdio bridge.
- `guest.capturePreview()` captures guest previews directly from Chromium through DevTools instead
  of reading textures back through a GPU device.
- Failure notices show **Show logs** and **Dismiss** instead of reopening the app automatically,
  and startup, setup and failure dialogs run through `sabine-service` so apps don't carry their own
  dialog window renderer.
- Pointer events over a page's open popup reach the page instead of a guest sitting behind it.
- On Windows, a minimized window counts as minimized regardless of the size Windows reports, and
  compiling the CEF host uses a shorter build directory under Sabine's data folder.
- On Linux, `AMD_DEBUG=nodcc` is added only for CEF runtimes before 160; runtimes from CEF 160 on
  keep AMD delta color compression enabled.
- Sabine unpacks `.tar.xz` archives alongside `.tar.bz2`, `.tar.gz`, `.tar.zst` and `.zip`.
- `.screen_share(width, height)` keeps a window no larger than its requested size.
- Package installers run without holding the app update lock, and Sabine's `sabine://` scheme
  handler, Linux seccomp filter, shared runtime server, OSR transport and file locking are hardened
  against leaks and edge-case failures.

# Sabine 0.120

- On Windows, a maximized or resized window shows its page at the new size instead of keeping the
  last frame at the old size until something else on the page changed.
- A window resized and quickly back, or moved to a scale that keeps its pixel size, lays its page out
  for its size instead of staying stuck on its last frame.
- On Linux, a page the compositor shows directly shows at a resized window's new size instead of
  keeping its frame at the old size until it painted again.
- Pages ask people to choose a folder with `files.chooseFolder()`, in the desktop's own file dialog
  attached to the window, and get its path back. On Linux it goes through the file chooser portal, so
  it also works inside a sandbox.

# Sabine 0.119

- `.screen_share(width, height)` opens a window at a share of the screen it opens on, so it opens
  larger on larger screens.
- On Windows, a video whose picture a page asked for before it loaded shows instead of staying blank.
- On Windows, videos open when their file name falls outside the system code page, such as one with an
  emoji in it.
- On Linux, videos played from an `http(s)` address start instead of staying black, and seek within
  what has already downloaded.
- Overlays on Windows show only what their page draws, with no frame, border or shadow around them, and
  take the shape of their input region.
- Apps drive their own updates through `handle.updates()` and `updates` in pages: they hear when a
  release is available, follow its download and install it when they choose, and Sabine no longer
  shows its own update window. `policy = "manual"` leaves checking to the app, and
  `sabine release-manifest --notes` adds release notes the app can show.
- On Windows, uninstalling an app that is still running closes it first instead of aborting.
- Hidden Linux windows keep their graphics device, so showing one again draws its last frame right
  away instead of starting the GPU over.
- Pages that repaint small areas, like a blinking caret, copy only what changed, and resizing a window
  no longer allocates new frame textures on every step.
- On macOS, tablet pens reach pages as pens, with pressure, tilt and the eraser.
- On Windows, a window on another virtual desktop counts as out of sight, so its page pauses like a
  minimized one.
- Dialogs over pages look like the desktop's own: a content dialog on Windows 11, an alert on GNOME and
  a message box on KDE Plasma, in the desktop's colors, and the desktop's own alerts on macOS and Luft.
- Message dialogs can mark a destructive button with `destructive_button` (`destructiveButton` in
  pages), and the prompt for leaving a page with unsaved changes marks its **Leave** button.
- Apps show alerts with `emitter.alert` and `dialog.alert` in pages: up to six buttons with roles,
  an optional text field and **Details**, as a sheet on a window or on their own. On Luft the
  desktop draws them, also for sandboxed apps.
- Sabine's own notices and questions show as Luft's alerts on Luft.
- Apps pin `specta = { version = "=2.0.0-rc.29", features = ["derive"] }`, the version Sabine now
  uses.
- When an app can't open, its notice is short, keeps the error under **Details**, and offers
  **Show logs** and **Open again**.
- Apps without an `id` take one made from their `name`, and development runs without either take one
  made from the executable's name.
- The documentation is published as `llms.txt` for tools that read it.

# Sabine 0.118

- Pages on Linux and macOS hear two fingers turning on a touchpad through `events.touchpadRotate`, in degrees
  clockwise around the pointer, for rotating a canvas or a map.
- Runtime downloads speak TLS through aws-lc-rs and offer the hybrid post-quantum key exchange
  X25519MLKEM768 first, and Sabine no longer pulls in ring.
- App updates from schelf.store are taken only when their feed carries both an Ed25519 and an
  ML-DSA-65 signature under the store's new root, so forging one needs both algorithms broken.

# Sabine 0.117

- Windows on Kestrel hear when their glass is Rina, clear glass that bends what is behind them
  through a bevel along their edge, as `backdrop: "rina"`, and can ask for it with
  `BackdropPreference::Rina`. Pages draw a much lighter tint over Rina than over Luca.
- On Linux, a global shortcut the desktop accepted without giving it keys, such as one another app
  holds, is reported as not registered instead of silently never firing.

# Sabine 0.116

- A window's background follows the desktop's light or dark appearance, so light windows no longer
  turn grey or dark while they open, close or fade. `.background_colors(light, dark)` sets one for
  each; the light default is `#fafaf9`.

# Sabine 0.115

- Further windows of an app open in the Chromium it already runs, so an overlay or a second window
  starts no new browser process.

# Sabine 0.114

- Pages on Linux can use WebGPU. It runs on Dawn's OpenGL ES backend inside Chromium's GPU sandbox,
  as a compatibility-mode adapter: request it with `featureLevel: 'compatibility'`.

# Sabine 0.113

- Opening an overlay where the desktop can't show one fails with an error the app can handle,
  instead of the window's fatal error. `sabine::overlays_supported()` and
  `appWindow.overlaysSupported()` say beforehand whether it can.

# Sabine 0.112

- `[sandbox] windows = "capture"` declares that an app records the windows it picks, such as a game,
  and shows overlays over them. On Luft the person agrees to it when installing the app, and
  Kestrel then offers the app the Wayland protocols for it without asking.
- `appWindow.open(url, { overlay: true })`, or `{ overlay: { anchor, margin } }`, and
  `SabineWindow::overlay(SabineOverlay)` open a window as an overlay, such as a hint over a game:
  transparent, above every other window, full-screen ones included, out of the taskbar, and leaving
  focus and the pointer to what is below. On Linux it is a `wlr-layer-shell` overlay surface; on
  Windows and macOS a topmost window that never activates and lets clicks through.
- `NativeVideo` plays several audio tracks of a file at once, mixed, each at its own volume.
  `setAudioTracks([{ id, volume }])` replaces `selectAudioTrack(id)`, `audioTracks` reports each
  track's `volume`, and `mixAudio: true` starts with every track playing, as for a recording with
  game audio and a microphone on separate tracks.

# Sabine 0.111

- Keep inset sheets rounded in square windows

# Sabine 0.110

- Windows on Kestrel hear when their glass is Niko, a blur of what is behind them in the lightness
  of the surface colour, as `backdrop: "niko"`, and can ask for it with
  `BackdropPreference::Niko`. Pages draw no tint of their own over Niko, as over Maris.

# Sabine 0.109

- Apps built with this Sabine ask for Sabine 0.109 or newer, which gives their pages
  `appWindow.setControlRegions`. Apps built with 0.108 could call it on an older Sabine that lacks it.

# Sabine 0.108

- A background app that can no longer open its window, such as one left running after you signed
  out, ends when you open it, so opening it again starts it afresh instead of doing nothing.
- Windows can have glass all around an opaque sheet: `WindowRegion::inset` is a sheet kept at set
  distances from the window's edges and `WindowRegion::around_inset` the glass around it, so only
  the glass is blurred and nothing is drawn beneath the sheet at any size.
- `appWindow.setControlRegions` moves the areas Sabine answers as a window's minimize, maximize and
  close buttons, for pages whose buttons move between layouts.

# Sabine 0.107

- Installing an app while a new Sabine is still being released, or after a release that never
  published, installs the newest Sabine that did publish instead of failing.

# Sabine 0.106

- Installing an app on a computer without Sabine, or one that needs a newer Sabine, finds the
  newest release from GitHub's release feed instead of its API, which refuses visitors after 60
  requests an hour from one address and made installs fail on shared networks.

# Sabine 0.105

- A maximized or resized window takes clicks across its whole new size straight away; its input,
  opaque and blur regions now apply with the frame that has the new size.
- Launching an app again right after closing it opens it, instead of handing the launch to the
  window that was closing.

# Sabine 0.104

- `SabineWindow::desktop_entry` shows a window as the app of another desktop entry on Linux, with
  its own name and icon, while it keeps the app's data.

# Sabine 0.103

- `appWindow.identifier()` gives a page its window's identifier, which `SabineWindow::parent_window`
  takes, so an app can open one of its own windows as a modal dialog of another on Linux.

# Sabine 0.102

- The CLI shows longer commands step by step in a terminal: `sabine bundle` draws Cargo's progress
  as a bar with the crate being built, compresses with a bar too, keeps the tools' own output for
  when a step fails, and ends with each package's size and the time it all took. Runtime installs
  and `sabine update` draw their downloads as bars, `info` and `runtime list` are laid out and
  coloured, and every command and flag has help. Piped or in CI, it prints plain lines as before.
- A window closing on Linux keeps its page until the window itself is gone, so the compositor's
  close animation shows the whole window instead of its empty frame.

# Sabine 0.101

- Apps built with this Sabine ask for Sabine 0.100 or newer, the first that installs their tar.zst
  bundles, so installing or updating one on an older Sabine updates Sabine first instead of failing.

# Sabine 0.100

Apps that carry Chromium download less. A standalone app from the `sabine new` template now
takes about 139 MB as a setup program, 152 MB as an MSI, 111 MB as a DMG and 122 MB as a portable
tarball, where it took about 169, 265, 176 and 156 MB.

- Windows setup programs and MSIs no longer carry the files a runtime links, such as every locale
  pack. The runtime lists them in `.sabine-links`, setup links them once the app is installed and
  uninstalling removes them, so repairing an app never touches them. A setup program that installs
  for the shared Sabine links its copy of the runtime again, which it used to leave as about
  170 MB of copies.
- MSIs are compressed with LZX, DMGs with LZMA, debs with `xz -9e` and rpms with zstd's long-range
  mode.
- Portable, `linux`, `windows` and `macos` bundles are `.tar.zst` tarballs, compressed with zstd's
  long-range mode, instead of gzip tarballs, and Sabine installs and updates apps from them. The
  `tar.gz` target alias is now `tar.zst`.
- The locale packs of a Chromium runtime are links to the English one on macOS too, which saves
  50 MB per runtime and per app that carries one.
- Windows runtimes leave out CEF's console bootstrap, `bootstrapc.exe`, which Sabine never runs.
- DevTools open with a fixed `SABINE_DEVTOOLS_PORT` and the default port too, not only when
  Chromium picks the port.
- On Linux, an app that was already running when system extensions were merged over `/usr`, such
  as a file chooser started at sign-in, opens new windows in the shared runtime again, instead of
  stopping with "The browser stopped repeatedly".
- Closing a window on Linux takes it off the screen in one go, with its page, instead of leaving an
  empty window and its backdrop up for a few frames.

# Sabine 0.99

- Sabine follows CEF's stable channel again: the daemon installs each new stable Chromium as it
  comes out, checks it against the size and SHA-1 CEF's build index lists, and validates it before
  any app uses it, instead of waiting for a Sabine release to move to it.
- `standalone = true` under `[app]` makes an app carry its own Chromium and Sabine host. It installs
  and runs without a network connection or the Sabine service, never registers with Sabine, and a
  later Sabine release can't change it. It updates itself from its installer packages: while it
  runs, it checks its update source every six hours, and offers a downloaded release the next time
  it opens.
- A Chromium runtime takes about 320 MB on Linux instead of 1.6 GB, and standalone apps that carry
  one shrink with it. Installing a runtime removes the debug info and symbol tables CEF ships inside
  its Linux libraries and keeps each library's build ID, so crash reports still symbolicate against
  CEF's download of that version.
- Pages draw their own context menu. Chromium never opens one: `menu.onContext` tells the page where
  someone asked for one, over the page or a guest, and which edits and spelling corrections apply
  there, `menu.run` does what a role such as `paste` does, and `spellcheck.replace` corrects the
  misspelled word. The window's context menu items are gone, with `SabineWindow::context_menu`,
  `menu.setContextMenu`, `BridgeEventEmitter::set_context_menu` and `MenuKind::Context`.
  Development runs open DevTools with F12 or Ctrl+Shift+I.
- Chromium's own text in pages, such as form validation messages, is English, and its locale packs
  are links to the English one, which saves 50 MB per runtime on Linux and Windows. Dates and
  numbers keep the system's format, and `navigator.languages` still lists the system's languages.

# Sabine 0.98

- An app records the oldest Sabine that runs it instead of the Sabine that built it, so an app
  built with a newer Sabine installs and opens on the Sabine a computer already has unless it
  relies on something that Sabine lacks. Apps built with this release need Sabine 0.95.
- Installing, opening or updating an app that needs a newer Sabine installs the newest published
  Sabine that runs it right away, skipping the soak and rollout, or an earlier one when the newest
  would stop other installed apps. When that doesn't work, its notice says whether the update
  failed, would stop other apps, or the Sabine it needs hasn't been released. Until now it said
  the computer couldn't update, even when no update had been tried.

# Sabine 0.97

- Files a person picks in a page's file input reach a confined app even outside its declared
  `filesystems`, through the document portal as dropped files do. The page couldn't read them
  until now.
- On Linux with NVIDIA's driver, the shared runtime no longer crashes as it quits after its last
  window closed. Each crash left a crash report behind, and systemd started the runtime again for
  nothing.
- When systemd gives up starting a shared runtime again, the next app starts a fresh one at once.
  Until now every later launch waited 10 seconds for the dead runtime, then started a Chromium of
  its own.

# Sabine 0.96

- A computer whose Sabine is newer than the latest published release no longer reports that
  release as an update its newer apps are holding back.

# Sabine 0.95

- A `[sandbox]` `talk` entry can reach one object of a name, as `name@/object/path`: the app calls
  its methods, reads its properties and hears its signals, and the name's other objects stay out of
  reach.
- `own` in `[sandbox]` lists the session bus names a confined app owns, such as its media player
  `org.mpris.MediaPlayer2.<app>`. It refuses the names `talk` refuses, the desktop's own services,
  such as the portals, notifications and the tray's watcher, and a wildcard over every media player.
- A confined app without `microphone` plays sound through a PulseAudio server of its own that
  refuses every record stream, monitors included. Until now it reached the desktop's PulseAudio,
  which let it record whatever it declared.
- `pipewire = true` lets a confined app speak to PipeWire itself, such as a music player that plays
  through it directly. PipeWire can't keep a client from recording, so it opens recording too.
- Chromium's media controls for what a confined app's pages play reach the desktop again; the bus
  filter kept Chromium from owning its media player name.

# Sabine 0.93

- Typed bindings write 64-bit integers as `number` again instead of refusing them, so sizes,
  counts and timestamps need no change. Send values that can go beyond 2⁵³ as strings.

# Sabine 0.92

- On Linux, an app's sound reaches the sound server under the app's name and id instead of
  Chromium's, so mixers list each app on its own and remember its volume and mute apart from other
  apps and from Chromium. Its first sound category, such as `Audio` or `Game`, gives the sound its
  role. Apps installed for every user, which share one Chromium, are listed together as Sabine.
- `alert`, `confirm`, `prompt` and leave-page prompts work in every window, drawn over the page
  in the context menu's look instead of returning at once.
- Apps show their own dialogs with custom buttons and a text field: `show_message` and `confirm`
  on the emitter, `dialog.message`, `dialog.confirm` and `dialog.prompt` from the app's pages.
- Apps add items to the context menu with `context_menu` and `menu.setContextMenu`, and pages
  open menus anywhere with `menu.popup`. Rust hears the items chosen through `on_menu_item`, pages
  through `menu.onSelect`.
- An app menu bar, set with `app_menu`, `[[menu]]` in `Sabine.toml` or `menu.setAppMenu`, with
  roles such as quit, copy and fullscreen and accelerators that work wherever the page leaves the
  keys alone. macOS shows it as the main menu, with a standard one when the app sets none; Windows
  as the window's menu bar; Linux pages draw it from `menu.appMenu`.
- The app's Dock or taskbar icon shows a badge and a progress bar: `app.setBadge` and
  `app.setProgress` from pages, `set_badge` and `set_progress` on the process handle. Linux docks
  that follow `com.canonical.Unity.LauncherEntry` show counts and progress, Windows draws them on
  every window's taskbar button, and macOS on the Dock tile.
- `appWindow.requestAttention()` and `WindowControl::RequestAttention` bounce the Dock icon, flash
  the taskbar button or mark the window on Wayland.
- `[[app.actions]]` in `Sabine.toml` lists things to start the app for in its Linux desktop entry,
  Windows jump list and macOS Dock menu. Choosing one starts the app with the action's arguments,
  or hands them to the running instance.
- `app.addRecentDocument` and `app.clearRecentDocuments` add files to the desktop's recent files,
  and take the app's own off again.
- Notifications carry an icon, a larger image and up to five buttons, and a reply button lets
  people answer inline where the desktop offers it: `icon`, `image` and `actions` from pages,
  `.icon`, `.image` and `.action(NotificationAction::…)` from Rust. A `click` event names the
  button and carries the reply, and Rust hears every click, reply, close and failure through
  `on_desktop_event` as `PlatformEvent::Notification`.
- Apps hear the system sleep and wake, the screen lock and unlock, and the power source and battery
  level change: `events.systemSuspend`, `systemResume`, `screenLocked`, `screenUnlocked` and
  `powerSourceChanged` with `system.power()` in pages, and `PlatformEvent::Power` with
  `SabineProcessHandle::power_state()` in Rust.
- `system.watchIdle(seconds, callback)` and `IdleWatch` report people going idle and coming back.
- An activity begun with `keepAwake: "system"` or `"display"`, or `.keep_awake(KeepAwake::…)` in
  Rust, keeps the machine from sleeping until it ends, and `SleepBlocker` does the same from Rust.
- Screen readers read and use the page: Orca through AT-SPI on Linux, Narrator, NVDA and JAWS
  through UI Automation on Windows, and VoiceOver through NSAccessibility on macOS. They get its
  roles, names, states, text with the caret, focus and live regions, and can focus, click, edit,
  select and scroll. Chromium builds the tree only while assistive technology reads the window.
- Confined apps on Linux reach the accessibility bus through a filter, as Flatpaks do, so screen
  readers read them without them reading other apps.
- Pages can use the camera, microphone, screen, location and the other browser permissions an app
  declares in `[permissions]`. The window asks people at its top and remembers their choice per
  origin, `.on_permission_request(...)` can decide first, and guests ask only for what
  `permissions` lists when they're created. Screen recording on Linux goes through the desktop's
  screen sharing portal, and macOS bundles carry the reasons and entitlements macOS asks for.
- The app's page has downloads of its own: `.on_download(...)` chooses where they go, the save
  dialog asks otherwise, `events.download` and `.on_download_updated(...)` follow them, and
  `downloads.pause`, `resume` and `cancel` control them.
- `[spellcheck]`, `.spellcheck_languages(...)` and `spellcheck.set(...)` pick the languages pages
  check spelling in, and `spellcheck.addWord` adds words to the app's dictionary.

- Apps change their windows while they run: title, size, minimum and maximum size, position,
  always on top, resizing, minimizing, maximizing and fullscreen, with `control_window` and
  `WindowControl` in Rust and `appWindow.setTitle`, `setSize` and the rest in pages. A window
  shows its page's `document.title` unless the app names it.
- Pages open and close windows of the app with `appWindow.open(url)` and `appWindow.close(id)`,
  and `system.displays()` with `events.displaysChanged` describe the displays.
- `Store` and `store.*` keep JSON values for the app, and `Secrets` and `secrets.*` keep text in
  the Secret Service, Credential Manager or login keychain.
- On Linux and Windows, Chromium writes crash reports into the app's data folder,
  `[crash] upload_url` sends them where the app says, and `CrashReports` lists and removes them. `.logging(...)` keeps the app's log and
  its pages' console in a file that starts over at 4 MB.
- `sabine new` asks for the app's id and starts from vanilla, React, Svelte, Vue or Solid.
  `sabine info` describes the setup, `sabine icon` makes the icon set, `sabine dev` rebuilds and
  restarts the app when its Rust changes, and `sabine bundle` takes several targets at once.
- Sabine installs exactly the Chromium build it was released with, checked against the size and
  SHA-256 it ships, and unpacks runtimes and apps without letting links point outside them.
- A store app's version has to be a version number, and installs and clean-ups stay inside the
  app's own folder.
- Apps confined with `[sandbox]` keep their own Chromium, reach only their own sockets, and talk
  over the session bus through a filter that lets through the names they list in `talk`.
- Bridge origins are `https`, or `http` on the computer itself. Popups in guests open only for
  `http` and `https` pages a click opened, and files from `sabine://file` can't run scripts.
- Clipboard writes from pages no longer hand files to other apps, and binary clipboard data
  travels as bytes. Tray icons come from the app's resources or bytes instead of any path.
- Signing keeps passwords off command lines: notarization uses an App Store Connect API key
  (`SABINE_NOTARY_API_KEY`, `_KEY_ID` and `_ISSUER`) or a keychain profile, and Windows signs
  through a temporary certificate store. App release workflows take named secrets
  (`APPLE_API_KEY`, `APPLE_API_KEY_ID`, `APPLE_API_ISSUER`) instead of all of them.
- The package has no default export, and typed bindings refuse 64-bit integers, which JavaScript
  can't hold exactly.
- Windows render without spinning while hidden, recover from GPU errors, keep their frames moving
  when Chromium falls behind, and redraw only what changed; window processes end Chromium gently
  so it saves cookies and storage, and files with names that aren't UTF-8 open.

# Sabine 0.90

- On Kestrel, a window hears which material its glass has: Luca, a blur of what is behind it, or
  Maris, the desktop's surface colour over a wide blur of the wallpaper, which a page draws no tint
  over. `system.appearance()` and `events.appearanceChanged` carry it as `backdrop`.
  `.backdrop(role, preference)` says whether the glass is a window's or a transient surface's,
  which follows the choice for panels and menus, and can ask for Luca or Maris.

# Sabine 0.89

- On Linux, an app keeps opening windows after an update replaced its files while it ran. Store
  installs put each version in a folder of its own under `releases`, with `install` pointing at the
  current one, and keep a version's folder while a process still runs it; window hosts start from
  the program the app runs, even when its file is gone.
- A background app with no window open moves to the version installed while it ran: the installer
  asks it to step down and starts the new version the way logging in does, and a launch of the new
  version takes over the running instance with its arguments and activation token. An app with a
  window open keeps its version until it's closed.
- `.on_quit(...)` runs before the app's process ends on its own, including before it moves to a new
  version, so the app can finish what it is doing.

# Sabine 0.88

- On Linux, files copied or dragged out of a window reach apps in a sandbox, such as Flatpaks and
  sandboxed AppImages. The window offers them through the document portal's file transfer next to
  `text/uri-list`, and registers them only when an app asks, on a thread of its own, with a key
  that works once.

# Sabine 0.87

- A file someone drops on a confined app's window or opens with the app reaches it outside its
  declared `filesystems`. Sabine shares each one the app can't open itself through the document
  portal, and the drop's files and `app.takeOpenUrls` name it where the portal shows it, so the
  page, Chromium and the app can all read it. `sabine::documents::within_reach` does the same for
  paths an app takes from its command line or the file chooser portal.
- A confined app writes its diagnostics again. Sabine's log folder didn't exist yet when the app
  was confined, so its rule never applied.

# Sabine 0.86

- A window can come back with what it showed when the desktop opens it again after signing in, as
  Luft does after an update restart or a crash. `appWindow.keepState` keeps the open document,
  folder or page as it changes, and `appWindow.restoredState` gives it back to the window the
  desktop reopens. Closing the window or quitting the app forgets it. Every window carries a key
  of its own as its Wayland toplevel tag, and the desktop names the windows it reopens in
  `SABINE_RESTORE_WINDOWS`. Elsewhere `keepState` does nothing.

# Sabine 0.85

- Nothing an app is started with reaches Chromium. A window host now starts only from the app's
  own launch and takes its configuration from the app over its input, so starting an installed
  app with its window host switch and a file of one's own can no longer open its profile with
  remote debugging, another page or another program as its browser. Arguments stay the app's to
  read, and remote debugging opens only in development runs or with `.debug(port)`.
- A confined app no longer reads home folders kept under `/var`, such as `/var/home` on
  Fedora Atomic and Luft. Its sandbox lets it read `/var/lib`, `/var/cache`, `/var/opt` and
  `/var/usrlocal` instead of all of `/var`.

# Sabine 0.84

- `[sandbox]` in `Sabine.toml` takes `x11`, `microphone` and `camera`, for an app to say that it
  opens X11 windows, records sound or uses cameras. They are off unless declared and reach the
  bundle's manifest with the rest of the declaration, for a system sandbox to act on.

# Sabine 0.83

- An app can keep a window open when someone asks it to close. `on_close_requested` hears the
  close button, the desktop's close shortcut and its taskbar, and answers whether the window
  closes, so an app in the middle of work that would be lost can ask first.
  `BridgeEventEmitter::close_window` closes one window from Rust, and `on_closed` hears once a
  window has closed.
- On Linux a window can open as a dialog of another app's window. `parent_window` takes the
  identifier the desktop portal hands a backend, and `modal` keeps people from using that
  window while the dialog is open, so a file chooser built with Sabine stays with the app that
  asked for it.
- The close button Sabine draws for a control region remembers the window's size and hides a
  window built with `hide_on_close`, as closing it from the desktop does. It used to close the
  window without either.

# Sabine 0.82

- A pen's side button that the compositor maps to a click, such as GNOME's and Luft's right click,
  clicks in the page. The pen sent the mouse button's own code, which Sabine dropped.

# Sabine 0.81

- App ids may use capital letters and underscores, as reverse-DNS ids such as
  `com.example.TextEditor` do. Sabine used to refuse them at startup. The id keeps its case
  everywhere it names something: the desktop entry, icons, data and runtime folders, the browser
  profile, the single-instance socket and Schelf feeds. Only a Debian package's name is
  lowercased, since Debian requires it.
- `sabine install` from a source folder keeps the app id as written instead of lowercasing it, and
  refuses an id it can't use instead of changing it.

# Sabine 0.80

- A finger or palm touching the screen while the pen writes stays a touch of its own. The pen
  shared its touch id with the first finger, so Chromium merged a palm that came down mid-stroke
  into the pen's stroke before the page could ignore it.

# Sabine 0.79

- Pages hear about the pen through `events.pen`: whether a pen or its eraser is near the screen,
  touching it, which barrel buttons are held, and how far it tilts. Chromium's pen input has no
  tilt and never reports a barrel button while the pen touches the screen, so a notebook can now
  shade with tilt, turn a barrel button into a temporary eraser and ignore the palm while the pen
  is near. The event reaches the page well under a millisecond after the window hears about it.
- Touch and pen positions keep their fractions of a pixel all the way to the page. They were
  rounded to whole pixels on the way in, so slow pen strokes came out as stairs.
- Every pen sample reaches the page, even while the browser is busy. A pen move used to replace
  one the browser had yet to take, which dropped points from strokes.
- On Linux, the first barrel button of a pen no longer acts as the tip. Pressing it while the pen
  hovered started a touch, and pressing it while writing ended the stroke. The first button now
  right-clicks while the pen hovers and the second middle-clicks.
- `SABINE_TRACE` prints how long pointer, touch and pen moves take to show, as the median, 95th
  percentile and slowest over about two seconds of movement. On Linux, while the compositor shows
  the page directly, it measures up to the moment the frame shows.
- The `sabine-pen` example shows pen, pointer and `events.pen` data and draws with them, for
  trying a pen with Sabine.

# Sabine 0.78

- On Linux, an app installed by a store shows its icon right away. Installing or removing one
  through `sabine-service` wrote the icons without rebuilding the icon cache, so a cache already in
  `~/.local/share/icons/hicolor` kept hiding them. Every install path now rebuilds the cache the
  same way, and uninstalling does too.
- Removing an app a store installed no longer fails with "Not a directory" when
  `~/.local/share/icons/hicolor` has an icon cache.

# Sabine 0.77

- The `sabine` command is part of Sabine now and updates with it. Each release carries the CLI in
  the same signed archive as the service and host, installed beside them, switched atomically and
  rolled back with them. The `sabine` on your `PATH` stays where it is and runs the CLI of the
  newest Sabine on the machine, the user's or the system's, so a CLI installed once never needs
  updating by hand, and one that came with a package or an operating system image is never written
  to. A `sabine` newer than the installed Sabine runs as it is. `sabine update` is still there for
  not waiting for the daemon; it no longer replaces any file. `SABINE_CLI_PINNED` keeps a `sabine`
  on its own version, for builds that pin a release.
- `sabine runtime install --system-wide` installs the CLI with the rest of Sabine, in
  `bin/versions/<version>/`.
- `sabine uninstall --system` leaves a `sabine` the system owns in place and says so.

# Sabine 0.76

- On Linux, files and text a page drags reach a window sitting above the app's own window, such as
  a viewer floating over a file manager. A Wayland window can't tell when the pointer is over
  another window, so the drag used to stay in the page until the pointer left the window's own
  rectangle, and letting go over the other window dropped it back in the page. The desktop now
  carries a page's drag from the moment it starts, as it does in browsers.

# Sabine 0.75

- On Linux, a window hands the page's frames straight to the desktop's compositor whenever it
  draws nothing over the page, instead of drawing every frame again with its own GPU device. A
  page animating at the display's rate, such as Magpie's music visualizer, takes about 70% less
  CPU in the window's process, and around a fifth less across the whole app. Popups, guests,
  tooltips, the context menu, native video and resizes still draw through the window's device,
  which takes the page over while they're on screen.

# Sabine 0.74

- A fullscreen window no longer has window control or drag areas. Clicks where the close button
  sits in the floating window used to close the app even after the page hid its buttons, so a
  button the page put in that corner in fullscreen, such as a menu, quit it. They come back when
  the window leaves fullscreen.
- Apps whose publisher deleted them from Schelf keep running quietly. Their feeds now answer
  `410 Gone`, and Sabine stops reporting a failed update on every check; it asks again once a week
  in case the app is restored. A `404` or a network failure still counts as a failed check.
- Guests and the `popup` surface follow the page's zoom. A guest placed from
  `getBoundingClientRect()` used to land at its unzoomed position and size once people zoomed the
  page, and clicks, scrolling, menus and text input went to the wrong place in it. Guests now move
  and grow with the page and their pages zoom along, the way an iframe would, so a guest stays over
  its placeholder at every zoom without new bounds. The back and forward mouse buttons also find
  the element under the pointer on a zoomed page.
- `sabine release-init` on an app that updated from an HTTP source drops its `url` when it moves
  `[updates]` to GitHub releases, so `Sabine.toml` still parses afterwards.
- `sabine release-manifest` refuses apps that update from Schelf even with `--base-url`, since
  installed copies only read the manifest Schelf signs.
- `sabine release-manifest` refuses an app that updates from GitHub releases when its repository
  holds other apps. Installed copies read the repository's latest release, which only ever belongs
  to one of them; apps in a repository with several update from Schelf or an HTTP source.
- `sabine uninstall` removes apps a store installed, as `sabine-service remove` does, instead of
  sending you to a package manager.

# Sabine 0.73

- A window's blur, opaque and input regions, its drag areas and its window control areas follow
  the page's zoom. Zooming an app with a glass sidebar used to leave the blur at the sidebar's
  unzoomed width, so a strip of blur ran past a sidebar that had grown, or stopped short of one
  that had shrunk. Native video stays over its element at every zoom too.
- Ctrl and +, - and 0 (Command on macOS) zoom a page in, out and back to 100% when the page
  doesn't handle those keys itself, as Ctrl and the scroll wheel already did. Each app remembers
  its zoom between launches.

# Sabine 0.72

- Files from `sabine://app` and `sabine://file` serve the byte range a page asks for. Ranges used
  to start at twice the requested offset, so seeking a song or video past its middle stopped it and
  seeking anywhere else played the wrong part.

# Sabine 0.71

- On Linux, a file opens as one of the app's documents when the desktop's MIME database gives it
  one of the types in `mime_types`, or a kind of one, as well as when its extension is listed under
  `[app.extensions]`. A text editor that lists `text/plain` opens `notes.txt`, a `Makefile` or a
  `.conf` file again, whether the desktop hands it a `file:` URL or a path, at launch or to the
  running instance.

# Sabine 0.70

- The release workflow builds apps that update from Schelf without publishing them: it skips the
  update manifest and the GitHub release, and doesn't need `SABINE_UPDATE_SIGNING_KEY`, so a Schelf
  workflow can call it when a GitHub release is published and hand the packages to the store.

# Sabine 0.69

- `[updates] provider = "schelf"` updates an app from schelf.store, with no URL or key to set.
  Sabine checks the store's update manifests against store keys that its built-in Schelf root key
  vouches for, follows the store's rollouts instead of the soak, and marks package downloads as
  updates.
- Sabine's service fetches Schelf's list of pulled releases every hour. A version on it can't open:
  the app explains why and offers to remove it where Sabine can. A version Schelf warns about opens
  after a notice shown once. This covers apps that update from Schelf and apps a store installed.
- `sabine-service install-store <archive> --id <id>` installs an app from the Linux archive a store
  downloaded and checked, with its launcher entry, icons and file types, and leaves its updates to
  the store, even when the app registers itself with its own `[updates]` later.
  `SabineService::install_store_app` does the same from Rust.
- `sabine-service remove <id>` and `SabineService::remove_app` take an app off the computer,
  keeping its data.
- Update manifests can carry `rollout` and `key`. `AppUpdateSource::manifest_url` takes the app id.

# Sabine 0.68

- Builds made by `sabine bundle` always run in production: they ignore `SABINE_DEV_URL`,
  `SABINE_ENV`, `SABINE_DEVTOOLS_PORT`, `SABINE_APP_ID` and `SABINE_MANIFEST_PATH`,
  and read their manifest only from the bundle, so setting a variable can no
  longer point an installed app at another page with the bridge and DevTools.
- The builder's `.dev_url()` is gone. Development runs take the development server's page from
  `SABINE_DEV_URL`, which `sabine dev` sets, and a staging page is a plain `.url()` that no longer
  turns the run into a development run. `.content_suffix()` now also applies to the development
  server's page.
- A page from an origin allowed only some commands lists just those in `bridge.commands`, and
  calls to any other command reject right away instead of timing out.
- `bridge.send` gets no answer back and holds no pending slot. When a window's queue is full the
  page hears `sabine.bridge.dropped` and a warning is logged to its console.
- The `allow` popup policy is gone; `openGuest` does what it did. An unknown policy fails
  `guest.create`.
- The popup surface no longer appears in `guest.list()` or sends guest events, and guests can't
  take Sabine's reserved ids.
- `GuestInfo.zoomFactor` reports the zoom the guest shows, kept between 0.25 and 5.
- Interrupted guest downloads carry an `error` naming why they stopped.
- Typed bindings take `CallOptions` (`signal` and `timeoutMs`), since typed commands don't take
  bytes. Run `sabine bindings` to update them.
- `BridgeEventEmitter::guest_control` takes the window whose guests it drives, and
  `SabineProcess::guest_control` drives the first window's, instead of every window's.
- During `sabine dev`, the development server's page can show and fetch `sabine://file/` URLs in
  apps with `local_files`, as the bundled page does.
- `sabine release-init` writes the release workflow, or moves an existing one onto the CLI's Sabine
  release, and stops when the app already has an update signing key instead of replacing it;
  `--rotate-key` replaces it on purpose.
- The release workflow from `sabine new` and `sabine release-init` accepts the WiX license MSI
  builds need, so a new project's first release no longer stops on Windows.
- `sabine release-manifest` writes manifests for HTTP update sources; `--base-url` names the HTTPS
  folder the packages are uploaded to.
- `policy = "notify"` downloads releases in the background and asks before installing each one the
  next time the app opens, archive installations included. `policy = "disabled"` turns updates off
  even when `[updates]` names a source, and `sabine update <app id>` respects it.
- A GitHub update source with a channel other than `stable` is refused when `Sabine.toml` is read,
  instead of stopping the installed app from registering.
- `sabine` refuses `Sabine.toml` keys it doesn't know and names them, so a misspelled key no longer
  does nothing. The app warns about them in its output and the `manifest` log.
- `[web] url` can't be combined with `entry`, `dist` or `build`. Bundles used to drop the `url`
  while the app run from source refused to start.
- `sabine dev` runs `dev_command`, and waits for a `dev_url` it doesn't start, in projects without
  a `package.json`, so development servers of any kind work.
- `sabine new` names the project folder, where the template's `package.json` is, as the web root.
- `sabine bundle` builds a release bundle, `portable` for the machine it runs on, unless told
  otherwise. `--debug` packages a debug build; `--release` is gone.
- Windows Start menu shortcuts from `sabine install` and installs for every user show the app's
  name instead of its id.
- Apps that call `SabineWindow::launch()` from their own `main` work in `exe` and `msi` installers.
- A diagnostic log that reaches 4 MiB keeps its newest 2 MiB instead of starting over.
- The app no longer reads `SABINE_WEB_ENTRY`.
- A page Sabine loads again on its own, to switch to software painting, after the browser stopped
  or after its renderer crashed, gets the links and documents the app was opened with again, so an
  app started with a document opens it even when the first page didn't survive.
- `on_desktop_event` hands Rust each tray click, global shortcut, later launch and link as a
  `PlatformEvent`, also while no window is open, so an app built with `.background()` or
  `.tray_app()` can react without a page. `GlobalShortcutActivation` and
  `SingleInstanceActivation` are exported for it.
- `SabineProcessHandle::quit` and `app.quit()` end the app, also one that runs in the background
  or hides its window on close. `BridgeEventEmitter::quit` is gone.
- `SabineProcessHandle::set_autostart` and `app.setAutostart()` turn the app's autostart entry on
  or off while it runs, for an in-app setting. Calling `.autostart(...)` again replaces the entry.
- An event the app sends a frozen page thaws it, so a tray app's hidden page still answers a tray
  click after it froze.
- Windows opened after Rust began an activity keep running for it like the windows before them.
- Development runs open the links passed on their command line, as in
  `sabine dev -- my-notes://open/42`.
- On macOS, a URL scheme the bundle doesn't declare is recorded in the diagnostics instead of
  stopping the launch, so `cargo run` outside the bundle works.
- `WindowRegion`'s shapes have the names the JavaScript `region` uses: `full()`,
  `rounded_rect(radius)`, `rounded_left(width, radius)`, `titlebar_and_sidebar(...)`,
  `content_after_sidebar(...)` and `content_after_sidebar_rounded_right(...)`, all following the
  window's size. The `adaptive_` names and the fixed-size shapes are gone; `rect` stays.
- `no_chrome()` and `SabineWindowChrome::None` are gone; use `frameless()`.
- `suspend_on_minimize` is gone. Minimizing counts as out of sight, so `suspend_on_occluded`
  covers it, and minimizing from the page or Sabine's controls suspends at once.
- The native messaging guide ships the host program as a resource, which the bundler copies into
  every package and signs with the app.

# Sabine 0.67

- On Linux with Mesa drivers the browser no longer waits for the GPU on every frame: its copy of
  each frame is fenced, Chromium's next draw and the window's GPU wait for it, so pages paint
  without holding up the browser. With runtimes on Chromium 158 or newer, which hand over finished
  frames, Linux no longer copies areas again in case they were copied while still being drawn.
- A second window that shares a running app's browser on Windows paints again; its frames were
  handed to the first window's process.
- Windows and macOS fall back to software painting when shared GPU frames don't work, as Linux
  already did, and large Windows software paints travel in shared memory instead of the socket.
- Guests are drawn in the order they stack, the order clicks reach them in, so a focused guest
  shows above the ones it overlaps.
- The Linux copy device is the GPU the desktop composites on, so laptops whose page renders on the
  discrete GPU no longer copy every frame across GPUs.
- Windows accepts RGBA shared frames, and reuses Chromium's pooled textures instead of opening
  them for every frame.
- A frame copy that never finishes is treated as a lost graphics device instead of reusing a slot
  the GPU may still be writing, and a late Windows fence signal can no longer cut the next wait
  short.
- A software paint with a rectangle beside the page no longer drops the whole paint, and capturing
  a guest preview no longer blocks the window while its pixels come back from the GPU.
- `Open DevTools` in development windows docks DevTools along the bottom of the window, on Linux
  too, instead of opening a separate Chromium window.
- When a development build cannot compile its Sabine host, it uses the installed Sabine's host if
  that one fits, and the error names what the build lacked when neither works.
- A page keeps a window from freezing only while it actually plays media; frames can no longer
  claim to be playing.
- Text around the caret reaches the input method without walking the whole editable on every
  keystroke, so long documents type as quickly as short ones.
- Releasing a mouse button outside a window that lost focus no longer leaves the page thinking the
  button is still held.
- Pages served from the app's files resume range requests from the right place.
- Guest and download payloads with escaped characters are read correctly.
- Development builds of apps no longer hold back Sabine updates; only installed apps that an
  update would stop running do.
- A second launch of a single-instance app reaches the running app before anything else, so a
  click on one of its links opens there at once, even while the first launch is still setting up
  or asking about an update. The instance is named by the app id unless `single_instance_id`
  names another, and on Windows the running app may take the foreground.
- Window hosts close when their app crashes on macOS and Windows too.
- Opening another window while the first is still starting no longer stalls the macOS tray,
  shortcuts and link handling, and the Windows tray menu no longer holds up the app's tray and
  shortcut changes while it is open.
- Command-line arguments open as documents only when they name a file with an extension listed
  under `[app.extensions]`; options and other files are left to the app.
- A native video that cannot be shown is recorded in the app's diagnostics and reported to the
  page as an `error` event, once until it shows again.
- The Linux tray icon keeps working after a change fails to reach the desktop, and tray images
  load without holding up the tray on macOS and Windows.
- Autostart entries are rewritten only when they change, and an entry the person turned off stays
  off.
- `app_chrome` makes the window frameless, so it no longer needs `.frameless()` beside it.
- Global shortcuts take the app's id, name and launch command from the window, so
  `GlobalShortcutRegistration` no longer has `app_id`, `app_name` or `desktop_command`.
- `SabineProcess::bridge_event_emitter` returns the emitter itself. Removed duplicates:
  `SabineProcess::emit_bridge_event` (use the emitter), `SabineWindow::opaque` (use
  `transparent(false)`), `SabineWindow::sabine_chrome` (use `chrome`),
  `SabineLifecyclePolicy::with_freeze_after` and `without_freezing` (use the window's
  `freeze_after` and `disable_freezing`), `AppChrome::titlebar_only`, and the unused
  `SabineWindow::app_updates` and `without_debug`.
- `sabine bundle --target portable` works on every platform: a zip of the app folder on Windows, a
  tarball of the `.app` on macOS and the filesystem tarball on Linux. Unpacked anywhere, the app runs
  in place and prepares Sabine on first launch.
- `sabine bundle` stops with an error naming the packaging tool it needs instead of writing a build
  script when the tool is missing.
- macOS signing signs each framework, helper and executable inside an app before the app, and
  notarizes and staples apps shipped in an archive. Windows signing also signs the app's DLLs.
- Release manifests take the app version from Cargo when `Sabine.toml` has none, like bundles do.
- Sabine updates itself reliably while systemd or launchd runs its daemon, and keeps running the
  installed version when an update cannot be downloaded.
- rpm app updates install with zypper on openSUSE, and every deb or rpm update is checked again in
  the elevated step before the package manager installs it.
- The Windows daemon comes back after a crash, as it does on Linux and macOS.
- Runtime downloads read the full CEF build index, which outgrew the old 10 MB limit, and retry
  when the index server fails.
- On Windows, a window that starts hidden, such as a tray app or palette, paints on the GPU like
  any other window.
- Fast scrolling and touch gestures no longer reconnect the page when Chromium falls behind:
  pending wheel turns and finger moves merge instead of piling up, and leaving the window always
  clears hover.
- Dragging shows the dragged picture under the pointer, also outside the window.
- Context menus show submenus and checked entries, and arrow keys open and close submenus.
- Pen barrel buttons click as right and middle buttons while the pen hovers.
- On Windows, the touch keyboard comes up when a touch or pen tap focuses a text field.
- The Linux print dialog stays over the window that printed.
- Windows no longer wake on a timer while waiting for Chromium, and recovering from a lost
  graphics device no longer holds up the window.
- An activity a page begins ends when the page reloads, navigates away, loses its renderer or its
  window closes, and keeps only its own window running. Pages list and end only their window's
  activities.
- On Wayland, `shell.openLink` and `shell.showFolder` let the app that opens take focus and keep the
  desktop's app chooser over the window. On macOS, `showFolder` opens app bundles in Finder instead
  of launching them, and on Windows it opens folders by their plain path.
- Accent color changes reach `events.appearanceChanged` and `--sabine-accent-color` on Windows and
  macOS too.
- macOS reports dismissed notifications as `close`. A notification shown with the tag of an earlier
  one closes the earlier one, and pages forget notifications people clicked.
- Clipboard requests from pages give up after 30 seconds and when the page goes away.
- `bridge.send` sends a command without waiting for its answer, and `NativeVideo` uses it for its
  frequent updates, so they no longer leave rejected promises behind.
- `appWindow.onControlsOverlayChanged` follows the corner the system's window controls cover.
- `WindowBackgroundEffect::Glass` is each desktop's standard material and the only one on Linux;
  Windows adds `Blur`, `Mica` and `MicaAlt`, and macOS `HudWindow` and `Sidebar`. `Acrylic`,
  `Vibrancy` and `UnderWindowBackground` are gone; use `Glass`.
- `BridgeCommandDescriptor` no longer has targets; register a command for one desktop under
  `#[cfg(target_os = "...")]`. `BridgeRuntime::new` takes only the handlers.
- Glass windows send the compositor far fewer region rectangles for rounded corners.
- The `notes` template and the example it comes from build their page with Bun, call their command
  through generated bindings and draw window controls only where the desktop has none.

# Sabine 0.65

- On Linux and macOS, a middle click on a page scrolls it as the pointer moves away from where it
  was clicked, like on Windows. Another click, a key or the scroll wheel stops it. Middle clicks on
  links still open them.

# Sabine 0.64

- Pages open web and mail links in the person's browser or mail app with `shell.openLink`, and
  folders in their file manager with `shell.showFolder`, through the desktop portal on Linux.
- Windows remember their size: `.remember_size()` opens the window at the size and maximized state
  it closed with. `.maximized()` opens it maximized.
- `AppEnvironment::app_data_dir` names the folder an app keeps its files in, the one Sabine's
  sandbox lets it write.
- `[resources]` in `Sabine.toml` ships files and folders beside the app, such as a helper program,
  and `sabine::resource_path` finds them during development and once the app is packaged.
- A double click on a part of the page that moves the window maximizes or restores it.
- `[updates]` with only `policy = "disabled"` keeps an app built in GitHub Actions from updating
  itself, without naming an update source or signing key.
- `description` in `[app]` describes the app in software centers and Linux packages.
- The Windows setup program offers a desktop shortcut on its finish page, and uninstalling asks
  whether to delete the app's data folder.
- Development builds use the installed Sabine's host when the runtime has no CEF SDK or cmake isn't
  installed, instead of failing to build one.
- Uninstalling Sabine from Windows Settings shows which apps still run on it and offers to
  uninstall them too, instead of doing nothing while any app remains.
- Sabine's setup, update and error windows follow the desktop's light or dark style.
- AppImages build on Ubuntu 24.04: the AppStream metadata of Linux packages names its developer
  by the app id's domain, which appimagetool's validator requires.
- On Kestrel, windows leave their edges to their pages, so scrollbars there can be grabbed:
  Kestrel resizes them from just outside instead.

# Sabine 0.63

- On Linux, an update of Sabine or its CEF runtime no longer stops apps from opening while the
  shared runtime from before the update still runs: apps join it until it quits, and the next one
  starts from the update.
- An app installed for one person, rather than for every user, keeps its runtime's data beside its
  own profile, so it opens while the shared runtime runs.

# Sabine 0.62

- On Linux, pages get the desktop's pointer and touch input again, so hover effects work.
- Logging out and shutting down no longer wait on an app's runtime socket to stop.
- App releases build each platform once and package every format from that build.

# Sabine 0.61

- On Linux outside an app sandbox, Sabine holds an app to its `[sandbox]` declaration with Landlock
  and a system call filter, without root or bubblewrap: its files, devices, TCP network, abstract
  sockets and signals, for the app and every process it starts. See
  [App sandbox](docs/implementation-guide.md#app-sandbox).

# Sabine 0.60

- On Linux, windows survive a crash of the Wayland compositor when the desktop starts it again on
  the same socket, as Luft's Kestrel and KDE Plasma do: they reconnect and come back with their
  page as it was. Chromium gets a Wayland display of its own in the Sabine host, so the browser and
  its pages keep running while the compositor restarts. See
  [Compositor restarts](docs/implementation-guide.md#compositor-restarts).

# Sabine 0.59

- A Sabine update never stops an installed app from running. When a release no longer accepts the
  build of an app on the machine, including apps installed for every user, Sabine holds it until
  those apps update or are removed and installs the newest earlier release meanwhile.
  `held_system_update()` reports what is waiting and for which apps; `sabine update` and
  `sabine-service maintain` print it.
- Bundles record the Sabine build they were made with as `sabine` in their manifest's `[app]` table.
- `sabine-service check-apps` fails when the Sabine it belongs to would not run an app installed for
  every user, for operating system image builds.

# Sabine 0.58

- Apps declare what they need from a sandbox in a `[sandbox]` table in `Sabine.toml`: `network`,
  `filesystems`, `devices` and the session bus names they `talk` to, in Flatpak's terms, or
  `unsandboxed = true` with a `reason`. `sabine dev` and `sabine bundle` check it, and every bundle
  carries it in its manifest, so a store or the system can show and enforce it before the app
  starts. See [App sandbox](docs/implementation-guide.md#app-sandbox).
- Only apps installed for every user, below `/usr/lib/sabine`, share a Chromium with each other.
  Other apps get a shared runtime of their own, so a page can never reach into another app's
  browser process.
- Inside a Flatpak-style sandbox, apps run their own Chromium, started through Zypak when the
  sandbox provides it, so renderers keep Chromium's sandbox.

# Sabine 0.57

- Sabine writes a TypeScript client for an app's bridge commands and events, so the page and the
  app share one contract instead of copies kept in step by hand. Commands registered with
  `bridge_typed` or `bridge_typed_async`, and events declared with the new `bridge_event`, go into
  the file `[bindings] path` names in `Sabine.toml`, as `commands` and `events` with the app's own
  types. Each type reads as the app sends it, and params as the app accepts them. `bridge_type`
  adds a type no command or event names, so shared page packages can have bindings too.
- `bridge_typed` and `bridge_typed_async` need params and results that derive `specta::Type`, next
  to serde's derives. Add `specta = { version = "=2.0.0-rc.27", features = ["derive"] }` to the
  app's dependencies.
- `sabine bindings` writes the file, `sabine bindings --check` fails when it is out of date, for CI,
  and `sabine dev` rewrites it before it starts the page. New apps from `sabine new` call their
  commands through it.
- Events declared as `BridgeEvent<T>` are sent with `BridgeEventEmitter::send`, and bytes events,
  `BridgeEvent<Bytes>`, with `send_bytes`.

# Sabine 0.56

- Merge pull request #5 from Lantharos/claude/laughing-mccarthy-0v3wo5
- Paint square corners and keep the setting in step with new windows
- Let apps square their window corners while they float

# Sabine 0.55

- Merge pull request #4 from Lantharos/claude/sabine-apps-not-opening-wjho3t
- Prepare Sabine 0.54
- Render the runtime probe with SwiftShader on Linux

# Sabine 0.54

- Fix Sabine apps on Linux whose window never appeared when Chromium couldn't hand the page over
  in GPU frames, such as when it couldn't allocate the buffers it shares them in or painted
  without the GPU. The window kept waiting for GPU frames: it starts its own graphics device only
  once the compositor shows the first of them directly, and software frames need that device.
  When Chromium paints without the GPU, or the loaded page still has no GPU frame 2 seconds
  later, the window now starts its device and shows the page in software frames.
- Fix Sabine apps on Linux with AMD graphics never getting GPU frames. Mesa laid the
  buffers Chromium hands each frame over in out with delta color compression, which Chromium
  couldn't use, so no frame reached the window. Sabine's Chromium now runs with `AMD_DEBUG=nodcc`,
  added to whatever `AMD_DEBUG` the app was started with.
- The runtime check that runs when Sabine installs or updates Chromium renders its test page with
  SwiftShader on Linux. From CEF 156, Chromium renders nothing when its GPU process can't start,
  as on machines without a display, so the check failed and a working runtime was set aside.

# Sabine 0.53

- Sabine has an icon of its own, a navy swallow on an ivory tile. The window that prepares Sabine
  and the notices it shows when an app can't start carry it, and on Linux the Sabine service adds a
  hidden `com.lantharos.sabine` desktop entry and icon, for every user when Sabine is installed
  system-wide, so task lists and system monitors can show the shared Chromium as Sabine. On
  Windows the Sabine service carries the icon in Task Manager and Installed apps, and on macOS the
  shared host does in Activity Monitor. Apps keep their own icons, including on their update prompts.
- Pages print through the desktop's own print dialog. On Linux, `window.print()` and the new
  `print.page()` and `print.element()` ask the print portal how to print, lay the page out on the
  chosen paper and pages, and send it to the printer without asking again. macOS and Windows show
  the system's print dialog.
- `print.files()` prints PDF, image and text files as one document, and Rust code does the same with
  `BridgeEventEmitter::print_files`. On Linux PDF files go to the printer as they are, with their
  pages chosen in the print dialog, and images and text are laid out on the paper chosen in it.
- Windows setup no longer fills its log with a line for every moment of the Chromium download and
  unpacking. The setup log, and the output of `sabine runtime install`, `sabine update` and
  `sabine-service ensure-runtime`, record each step once with a percentage every tenth of the way
  and the result, while the progress bar of the `.exe` and MSI setup wizards follows the work
  smoothly.

# Sabine 0.52

- Fix Sabine apps failing to open on Linux with "The application could not continue" after the
  computer's hostname changed, as it does on laptops that take their name from the network, or
  after a crash or power loss. Chromium found the lock its last run left in the app's profile,
  took it for another computer using that profile and tried to ask in a dialog the desktop can't
  show. Sabine now clears a lock no running Sabine browser holds before Chromium starts, and a
  shared Chromium no longer takes an app's profile while the app's own Chromium still runs after a
  hostname change.

# Sabine 0.51

- Fix Sabine apps crashing as they quit on Linux, most often with NVIDIA's driver, sometimes
  reported as "double free or corruption". The window tore its graphics device down on another
  thread while the process was already exiting, so the driver freed its own state twice. The
  window now destroys its device before it exits, and quitting an app ends it with status 0.
- An app stopped with `SIGTERM` or `SIGINT`, such as by a system monitor or `systemctl stop`, ends
  by that signal instead of exiting with a status, so whatever stopped it sees that it did.
- Tapping or clicking into a text field on Linux asks the desktop for its on-screen keyboard.
- An app no longer claims the shared Sabine host is out of date when another copy of the app,
  running with another version of Sabine, has its data open. The window says so and asks to close
  the other copy, and says the app needs another version of Sabine only when its own host doesn't
  match. A shared Chromium left over from another Sabine build hands the window to the app's own
  Chromium, and a browser connection that breaks while it starts is retried.

# Sabine 0.50

- Sabine apps on Linux share one Chromium. Each app keeps its own profile, storage and page
  processes, while the browser, graphics and network processes run once for all of them, so five
  apps open together use about half the memory and an app opened while another is running shows its
  first frame in under 100 ms. If the shared Chromium stops, windows keep their last frame and come
  back on their own. Apps that want a Chromium of their own set `shared_runtime = false` under
  `[app]` in `Sabine.toml`, or call `.shared_runtime(false)` on `SabineWindow`. An app's profile
  moves into the shared Chromium's folder the first time it uses it, and back if it opts out.
- A launching window shows its page's first frame without waiting for its graphics device to start.
- Chromium's browser process stays in the app's own systemd unit instead of moving into one named
  after Chromium, so memory limits, the out-of-memory killer and desktop portals see the right app.
- `autostart_arguments` under `[app]` names the arguments an app starts with when it's set to start
  at login, such as `--background`.
- `SabineWindow::background()` launches an app without its window, so neither the window host nor
  the browser runs until someone opens the app. Closing the window ends both while the app keeps
  running, and opening the app again brings the window back. Apps that sync or listen in the
  background, such as a mail app started at login, use a fraction of the memory while their window
  is closed. `SabineProcessHandle::present` opens or focuses the window from app code, for example
  when someone clicks one of the app's notifications, and `SabineWindow::on_launched` hands app code
  that handle.
- `on_visibility_changed` hears a window that closes as hidden.
- `SabineProcess::id` is `None` while the app has no window.

# Sabine 0.48

- Fix windows that stopped showing anything new while the desktop kept them suspended though they
  were in plain sight, as Mutter-based desktops can. Hovering, typing and animations stayed
  invisible while clicks still worked. A window starts drawing again as soon as the pointer moves
  or clicks on it.
- Fix the Sabine service failing at every login after an operating system update replaced the
  system-wide Sabine with a newer version, until it was restarted by hand. A system-wide install on
  Linux now ships the user unit that starts the service, pointing at whichever version is active,
  and the per-user unit an older Sabine wrote is removed. Per-user installs point their unit at the
  active version the same way, so updates never leave it behind.

# Sabine 0.47

- `appWindow.activationToken()` gives a page a token that lets another app's window come to the
  front, for handing something to that app because the person asked to, such as opening a link in
  the browser or a folder in a terminal. On Wayland the window makes it from its keyboard focus, so
  the desktop only honors it while the window is the one being used. Pass it to the app being opened
  as `XDG_ACTIVATION_TOKEN`, or as the `activation_token` of a portal request.

# Sabine 0.46

- Sabine's loading screen is off by default. A launching window appears with its page's first
  frame however long that takes, and a window on screen keeps its last frame while its page reloads
  or its browser restarts. Apps that want the loading screen enable it with `splash = true` under
  `[window]` in `Sabine.toml`, optionally with `splash_delay_ms`, or with `.splash(true)` and
  `.splash_after(delay)` on `SabineWindow`.
- Touchpad scrolling moves pages as far as the fingers travel on scaled displays, where it used to
  scroll farther by the display scale, such as 1.5 times as far at 150%. Mouse wheels scroll as
  before.
- Fix Linux windows on NVIDIA keeping parts of an older frame after the page changed, such as a
  settings page showing the previous page's title until something else repainted. NVIDIA's driver
  lets a frame be copied before Chromium has finished drawing it. A part that changed is now copied
  again with the next frame, and once a page stops painting for 100 milliseconds, its last frame is
  copied again whole, without asking Chromium for another one.
- Fix icon edges and rounded corners on Linux staying as they were before an animation, since
  Chromium changes them without reporting it. The whole copy after a page stops painting picks
  them up.

# Sabine 0.45

- Launching windows appear with their page's first frame. Sabine no longer maps a window on its
  loading screen after 120 milliseconds; it waits for the page and shows the loading screen only
  when a launch takes longer than 1.5 seconds. Once the page is ready, the loading screen fades out
  over it instead of disappearing in one frame.
- On Wayland, an app's first window passes on the activation token it was launched with. A window
  that takes a while to appear no longer jumps in front of whatever the person switched to while it
  started; the desktop opens it behind and shows that it wants attention instead.
- `appWindow.revealWhen(ready)` keeps a window off screen until the page's first real view is in the
  document, for pages that fetch what they show after loading. The window appears with the next
  frame the page paints, or after five seconds at most.
- On Wayland, a window that is maximized, restored, snapped or made fullscreen shows its new size
  together with the page painted at it, instead of first showing the old picture or the bare
  window background at the new size. The window waits up to 100 milliseconds for the page; while
  an edge is being dragged it keeps up with the pointer as before.

# Sabine 0.44

- Sabine uses zbus 6 on Linux. Apps that talk to D-Bus themselves should move to zbus 6 as well, so
  they carry a single copy of it. Sabine no longer depends on ashpd or ksni: it calls the desktop
  portals and serves its tray icon over D-Bus itself.
- `sabine::async_runtime()` returns the Tokio runtime Sabine awaits async bridge handlers on. It now
  has two worker threads and also runs Sabine's notifications, tray icon, appearance and portal
  requests, so apps can spawn their own async work on it instead of starting another runtime.
- `bridge_typed_async` registers an async command with typed params and a JSON answer, as
  `bridge_typed` does for synchronous ones.
- New projects build their release binaries with fat link-time optimization, one codegen unit and
  stripped symbols, which roughly halves the size of an app. Add the same `[profile.release]` to
  existing apps, as the README shows. Sabine's own binaries are built this way too.
- Sabine uses the glow and pollster versions its graphics and file dialog dependencies use, so apps
  no longer link two copies of each.

# Sabine 0.43

- Fix building apps without a lockfile. Every 8.x release of the zip crate Sabine used was pulled
  from crates.io; Sabine now uses zip 9.
- Fix Linux windows switching to software painting after the graphics driver reset. The browser's
  copy device now reopens on the GPU, imports Chromium's frames again and repaints every page, as
  on Windows. Software painting is left for a GPU that does not come back within 20 seconds.
- Fix Linux windows on NVIDIA crashing while they recreate their graphics device after it was lost.
- A page that loaded but shows no frame within 10 seconds is now only logged, with what the window
  received and what it expected. The window no longer switches to software painting or closes.
- On Linux, a browser whose GPU frames have not reached the window 2 seconds after loading now
  logs why they were dropped and what the window needs, and keeps painting on the GPU instead of
  reopening the page with software painting.
- Fix windows at fractional display scales, such as 133% or 175%, staying on their loading screen
  at some sizes. Chromium rounds a page's pixel size up, so a 1180-point window at 133% gets a page
  1574 pixels wide, while Sabine expected 1573 and turned every frame down. Sabine now expects the
  exact size Chromium paints, on every platform.
- Fix open windows turning blurry and no longer updating after the display scale changed while
  they ran. They now repaint at the new scale.
- Pages are drawn pixel for pixel onto the window, so they stay sharp at fractional scales,
  including below the titlebar of windows with Sabine's own chrome.

# Sabine 0.42

- Fix Linux windows staying on their loading screen whenever the display is scaled, such as at
  125% or 200% on a laptop. Chromium took the scale of off-screen pages from a native window they
  do not have and always painted at 100%, so no frame ever matched the window. Pages now paint at
  the window's scale, on the GPU.
- A window whose page has loaded but shows no frame within 10 seconds no longer waits forever. It
  logs what it received and what it expected, switches to software painting on Linux, and closes
  with that diagnostic if the page still does not show. When the GPU path drops every frame, the
  log now says why.
- `SABINE_CHROMIUM_LOG` names a file for Chromium's browser log.

# Sabine 0.40

- Fix Linux windows, mostly on NVIDIA, keeping blank or partly drawn areas after a resize or
  maximize until those areas changed again. Once a resize settles, Sabine repaints the whole window
  once.
- A frame that follows one Sabine skipped is now copied whole, since the area Chromium reports as
  changed is relative to the frame before it.
- Fix windows closing with "Could not restore GPU rendering" after the graphics driver reset, such
  as when Windows recovers a stalled GPU. The window now finds the adapters the driver offers after
  the reset, waits for one while the driver restarts, and keeps painting on the GPU. On Windows,
  the browser's frames follow the reset too, and a window that comes back on another adapter
  restarts the browser there instead of asking to restart the app.

# Sabine 0.39

- Frameless windows get Windows 11's rounded corners. Windows 10 keeps them square.
- Windows bundles write the app's icon into its executable, and windows show it in their title bar,
  the taskbar and Alt+Tab. The setup program and its uninstaller use the icon too, instead of the
  installer's default one.
- Setup programs can show the app's own artwork on their welcome and finish pages, from
  `installer_image` in `Sabine.toml`.

# Sabine 0.38

- Linux windows paint with the GPU on CEF 156.0.3 and newer, including on NVIDIA. Chromium's
  frames reach the window as dma-bufs without passing through the CPU, and only the area that
  changed is copied. Older runtimes, and graphics devices that cannot share frames, keep painting
  in software.
- Apps can be installed for every user of a machine, such as in an operating system image.
  `sabine runtime install --system-wide` puts the Sabine service, host and CEF runtime in the
  system's Sabine folder, and `sabine install --bundle --system-wide` installs an app with its
  desktop entry and icons in the system's folders. `--root` stages either into an image or package
  tree. Apps then start for every user without preparing anything, and users' Sabine services no
  longer download a runtime of their own while the machine provides one.

# Sabine 0.37

- Fix a file a page drags out being listed twice when the page had been handed that file before,
  such as by a drop, as Chromium then keeps its link next to the file.
- On Linux, an app no longer takes back the links it handles every time it starts, so a default
  the user chose for a scheme like `mailto` stays. An installed app handles its links through its
  own desktop entry, with its name and icon, instead of a hidden stand-in.

# Sabine 0.36

- The app's own pages get the paths of dropped files: each dropped `File` has a `path`, and the
  drop's `text/uri-list` lists the files as `file://` URIs. Other origins and guests get neither.
- Pages can drag files to other apps, and to other windows of the same app: the `file://` URIs a
  page sets as `text/uri-list` in its `dragstart` handler leave the window as files, which
  Chromium would otherwise hide from other apps.
- Fix drops from other apps listing text, HTML and link types with nothing in them.
- Pages hear `dragover` every 350 ms while the pointer rests during a drag, as in browsers,
  so a drop on the element the pointer only just reached lands there instead of opening the
  dropped file in the window.
- Text and HTML dragged in from other apps reach pages on Wayland compositors without data
  control, such as GNOME's, which only accepted files before.
- Fix drags out of the window failing to start on Wayland when the seat had no keyboard: the drag
  now uses the seat whose pointer started it.
- Fix the edit menu and tooltips being drawn under the page wherever the page is opaque, which
  left the menu without a background outside a glass window's see-through areas. The window now
  draws everything in order.
- The edit menu follows the desktop's light or dark preference instead of the window's theme, which
  could be missing or stale.
- Clicking a notification brings its window forward. On Wayland it uses the activation token the
  notification server or portal sends with the click, and a window already on screen comes
  forward with a token, such as one passed to `appWindow.focus`, without being opened again.
- Notifications take an urgency and a freedesktop category, from Rust with
  `Notification::urgency` and `Notification::category` and from pages with the `urgency` and
  `category` options.

# Sabine 0.35

- Sabine cleans up apps that are gone for good. An app whose program has been missing for a week,
  and a development build from `sabine dev` not launched for 30 days, are removed along with
  everything Sabine kept for them, including their login item, browser extension hosts, staged
  updates, Linux URL handlers and browser profile. Installed apps are never removed for being
  unused.
- Windows no longer tear down their page after being out of sight for a while and show a resuming
  screen when they come back. Sabine now freezes the page instead: no JavaScript runs and its
  caches, decoded images and GPU memory are released, while everything it holds stays in place, so
  it continues instantly with its scroll position, input and state. Pages playing audio or video,
  in a call, or running an activity that keeps them running are never frozen, and the document
  receives the standard `freeze` and `resume` events. `.app()` windows freeze after five minutes
  out of sight, palettes and tray windows after a minute.
- `hibernate_after`, `disable_hibernation` and `memory_saver` are replaced by `freeze_after` and
  `disable_freezing`, and `SabineLifecyclePolicy::memory_saver_hidden_window` is gone. Activities
  take `keepRunning` instead of `preventsHibernation`, and `activity.list()` reports
  `keepingRunning` instead of `hibernationBlockers`.
- Chromium no longer keeps a spare renderer process warm, which saved nothing for apps that rarely
  open new sites and cost a whole renderer's memory each.
- Sabine runs only on Wayland on Linux. X11 sessions are no longer supported: the X11 clipboard and
  keyboard grab are gone, Chromium always uses its Wayland backend, and packages no longer depend
  on `libxkbcommon-x11`.
- Play native video on macOS through AVFoundation and on Windows through Media Foundation, with the
  page's own controls, subtitles, audio tracks and rounded corners, in transparent windows. On
  Windows, video frames reach the screen without redrawing the window. A subtitle's `end` is `null`
  on macOS, where it shows until the next one replaces or clears it.
- Drag and drop works like in a browser: drag within the window, drag out to other apps, and drop
  files, links and text in, with files in `dataTransfer.files`. The `window.fileDrag` event is gone;
  use the standard drag and drop events instead.
- Editable fields show a context menu with cut, copy, paste, select all and spelling suggestions.
- File inputs open the desktop's file dialog, attached to the window.
- Every CSS cursor works, including custom images and `cursor: none`.
- Command shortcuts for copy, cut, paste, undo, redo and select all work on macOS.
- Trackpad scrolling keeps sub-pixel motion, and pinching reaches pages as Ctrl+wheel. Pens hover
  pages, and touches lifted outside the page end properly.
- Minimized windows on Windows suspend their pages like covered windows on Wayland.
- Windows on Windows and macOS present without waiting for the display, and windows connect to
  their browser over a local socket instead of TCP.
- Hidden windows stop painting unless they keep their last frame, and GPU-shared frames copy only
  the area that changed.
- Guest previews can be captured on Windows and macOS.
- Tray icons behave the same on every desktop: left click opens the app, right click shows the
  menu, and menus can have submenus and checkboxes and change while the app runs. macOS menu bar
  icons no longer show the app's name and follow the menu bar's appearance.
- Global shortcuts accept any key, are requested together on Linux, and a shortcut another app
  holds no longer stops the app. Pages hear about refused shortcuts with `globalShortcut.failed`.
- Registering global shortcuts no longer hides the app's launcher entry on Linux.
- Tray icons and global shortcuts also work for apps that run their own event loop.
- Window regions keep working on Linux compositors without blur, and now work on macOS and Windows.
  Windows materials cover the whole window and follow the light or dark theme as it changes.
- Resize edges no longer take clicks in windows with system decorations.
- App-drawn titlebars keep the macOS traffic lights, and pages can tell which corner they cover
  with `appWindow.controlsOverlay()`.
- Clicking the Dock icon brings back a running macOS app's window.
- Pages can read and write any clipboard type on Windows and macOS.
- Pages can take the system's keyboard shortcuts on macOS once the app has Accessibility
  permission.
- Pages and Rust can show desktop notifications.
- Apps and pages can follow the desktop's light or dark preference and accent color.
- Fix pages losing their stored data when the cache folder is reached through a symbolic link:
  Chromium rejected the profile path and kept everything in memory.
- `skip_taskbar` and `always_on_top` work on Linux under Kestrel, so palettes and tray windows stay
  out of the taskbar and window switcher and above other windows there too.
- Async bridge handlers no longer occupy a bridge worker while they wait, so a slow handler cannot
  stall other commands, and Tokio timers and I/O work inside them.
- `NativeVideo.isSupported()` is false in windows that cannot show native video.
- The TypeScript helpers type every Sabine event, activity and guest result, and add listeners for
  tray, global shortcut, second-launch, renderer-crash and guest lifecycle events.
- Guests can navigate to inline HTML, `guest.list()` returns the guests themselves, and Rust can
  cover and uncover guests with `GuestHostControl::SetCovered`.
- The single-instance event reports its policy as `allowMultiple`, `reuseExisting` or
  `focusExisting`.
- The npm package includes the native video modules it imports.
- `cargo run` finds the app's `Sabine.toml` from anywhere in a workspace.
- Remove bridge command permissions, which the app granted to itself and so protected nothing.
- Uninstalling an app removes its login item, browser extension hosts, staged updates and
  downloads, on every platform, and installed update packages are deleted once applied.
- Upgrading an MSI package no longer removes the app's browser extension hosts.
- Apps can list file extensions for their document types under `[app.extensions]`: Windows offers
  them under Open with, macOS declares them by type identifier, and Linux packages teach the desktop
  the extensions.
- deb, rpm and AppImage packages install themed icons and AppStream metadata, and RPMs install on
  openSUSE and other RPM distributions.
- `.exe` updates install silently, and macOS asks for an administrator only when the app cannot be
  replaced otherwise.
- `sabine bundle` signs and notarizes macOS apps and signs Windows apps and installers when signing
  is configured.
- Releases include ARM64 Linux and Windows builds, Windows setup executables, and updates for apps
  installed with `sabine install --bundle`.
- Register browser native messaging hosts for Chrome Beta, Dev and Canary, Edge and Brave channels,
  Vivaldi Snapshot, LibreWolf, and Flatpak and Snap browsers.
- The Sabine service starts at login on Linux sessions without systemd.
- Sabine requires CEF 154 or newer.
- Apps built before Sabine recorded compatibility metadata, and release metadata signed in the old
  format, are no longer accepted. Rebuild such apps with this version.
- Keep apps that only open from their URL schemes or documents out of launchers with
  `listed = false` under `[app]` in `Sabine.toml`. They stay installed and keep their handlers:
  Linux desktop entries are marked `NoDisplay`, Windows installs skip the Start menu shortcut, and
  `sabine install` on macOS registers the bundle with Launch Services instead of placing it in
  `~/Applications`.
- Windows installers register an app's URL schemes during installation, so links open it before
  its first launch, and remove them when it is uninstalled.
- `sabine uninstall` removes the URL scheme and file type registrations an app made: its scheme keys
  on Windows, its hidden URL handler and `mimeapps.list` defaults on Linux, and its Launch Services
  record on macOS. Registrations that another installation has since taken over are kept, and
  Windows `.exe` uninstallers now leave such schemes alone too.
- `sabine uninstall` and Windows `.exe` and MSI uninstallers remove the browser native messaging
  manifests an app wrote, and on Windows the registry keys pointing to them, as long as they still
  launch that installation.
- `sabine uninstall` without `--purge` no longer leaves the installation's file list and an empty
  installation folder behind. Browser profiles and files people added to the folder are still kept.
- Linux URL handlers name their program in `TryExec`, so desktops ignore a handler left behind after
  a deb, rpm or AppImage package is removed.
- Register browser native messaging hosts for Vivaldi, Opera and Helium as well, and remove them
  again on uninstall. Zen already reads the Firefox manifests.
- Fix URL handlers and native messaging hosts of apps run from an AppImage pointing into the
  AppImage's temporary mount, which disappears when the app exits. Handlers now launch the AppImage
  file, and hosts inside it start through a launcher that runs them from the AppImage, which needs
  the app to be rebuilt with this version. Sabine's record of the app names the AppImage file too.
- Fix Linux apps crashing at startup, over and over, when the desktop's settings portal is not
  running. Chromium's GTK 4 integration called into GTK 3 when it found no text scaling setting,
  so Sabine now has Chromium use GTK 3, which reads the desktop's settings without the portal.

# Sabine 0.33

- Pause pages while the desktop hides their window. On Wayland compositors that mark minimized or
  covered windows as suspended, such as Kestrel, and on X11 when a window is fully covered,
  Chromium stops rendering the page and throttles its timers until the window is seen again; a
  minimized Barometer went from 7.5% of a core to 0.4%. Pages can follow the window's state with
  `appWindow.visible`, `appWindow.suspended` and `appWindow.onVisibilityChanged` from
  `@lantharos/sabine`, and Rust code with `SabineWindow::on_visibility_changed`. The internal
  `window.__sabineLifecycleSet` hook is gone.
- Fix Chromium spinning at full speed after a window was minimized or hidden on Linux. The window
  cancelled an input method composition even when none was open, which set the page and browser
  processes messaging each other without end, at about one and a half cores, even after the window
  was shown again.
- Paint software frames with one copy instead of two. The window writes each changed region from
  Chromium's shared memory straight into its GPU texture rather than patching a full copy of the
  page first, which cut the window's CPU time by about a fifth while scrolling a large folder in
  Rover, and it no longer keeps that copy of every window's pixels in memory.
- Only the primary mouse button moves or resizes a window from drag regions, resize edges and
  window controls; other buttons reach the page, so right-clicking empty space in a draggable
  sidebar no longer starts a window move.

# Sabine 0.32

- Fix Linux pages rendering without Chromium's built-in styles, which showed the contents of
  `<head>` as text: renderers could not find `resources.pak` and `chrome_100_percent.pak` beside
  the runtime library. Existing runtimes are repaired on the next launch or update.
- Play H.264, HEVC, AAC and other media Chromium cannot decode through `NativeVideo` on Linux. Video
  is decoded in hardware where available and shown on a native surface beneath the page, with the
  page's own controls, subtitles, audio tracks and fullscreen.
- Let launchers find apps by other names: `generic_name`, `categories` and `keywords` under `[app]`
  in `Sabine.toml` go into desktop entries, with `categories` replacing the fixed `Utility`.
- Keep windows responsive while they are not being shown: presenting now waits for the compositor
  to ask for a frame instead of blocking the window until the display catches up, and Linux windows
  present in mailbox mode where the driver supports it. Bridge calls from animating pages return
  within a millisecond instead of one display frame, and out-of-view windows no longer stall for up
  to a second on every paint.
- Fix copy and paste on Linux: pages now use the desktop clipboard for Ctrl+C, Ctrl+X, Ctrl+V,
  Ctrl+Shift+V, `navigator.clipboard` and cut, including HTML and images, and selecting text or
  middle-clicking uses the primary selection. The app's own pages can read the clipboard without
  a prompt. `clipboard.read()` and `clipboard.write()` in `@lantharos/sabine` take any MIME type,
  such as a file manager's copied files.
- Change a window's blur, opaque and input regions while it runs, with `set_regions` and
  `set_regions_of` in Rust or `appWindow.setRegions` in pages, so an app can drop a hidden
  sidebar's blur without restarting.
- Send events to one window with `emit_to` and `emit_bytes_to`. Bridge commands name the window that
  called them in `command.window`, so apps with several windows can answer only that one.
- Sending events now waits while a window catches up instead of dropping them once 512 are queued,
  and a burst of events no longer closes a window's connection to its pages.
- Move bytes between pages and the app without JSON or base64: calls can carry a `body`, handlers
  can answer with `BridgeResponse::bytes`, and `emit_bytes` streams bytes such as terminal output.
  Pages receive a `Uint8Array`.
- Choose the DevTools port of development runs with `SABINE_DEVTOOLS_PORT`, so several apps in
  development no longer collide on 9222. `0` picks a free port.
- Add `appWindow.inhibitShortcuts(enabled)` so pages that record keyboard shortcuts receive keys the
  desktop normally keeps for itself, such as the Super key or Alt+Tab. It works on Wayland, X11 and
  Windows and rejects on macOS.

# Sabine 0.31

- Fix typing punctuation in pages: characters such as `.`, `-`, `$`, `#`, `%` and `'` were sent to
  Chromium as the Delete, Insert, Home, End and arrow keys, deleting text or moving the caret. Keys
  now report the same `key`, `code` and `keyCode` values as browsers.
- Fix Enter in text areas and editable content, which inserted nothing and could not submit forms.
- Report `event.code` for every key, and include Shift, Control, Alt, Meta, Caps Lock, Insert and
  other named keys that pages previously received as unidentified keys. Modifier keys now report
  their own modifier state the way browsers do.
- Apps that the installed Sabine no longer supports fetch their newest release right away instead of
  waiting for the soak period, and offer a downloaded update before showing the incompatibility
  notice.

# Sabine 0.30

Apps built before this release must be rebuilt: the host protocol changed, so the minimum
supported app build rises to this release. Local pages now load from `sabine://app/`, so data a page
kept in browser storage under its old `file://` origin does not carry over.

- Serve local app files from `sabine://app/`, a secure origin limited to the entry's directory.
  Pages can no longer read other files on disk, byte ranges are supported for media, and every page
  under the app origin keeps bridge access, including multi-page apps and client-side routes.
- Let apps opt into local file access with `local_files = true` under `[web]` or
  `.local_files(true)`, and build file URLs with `fileUrl` from `@lantharos/sabine`.
- Add accelerated painting on macOS through shared IOSurfaces, with no copy through system memory.
- Import each accelerated paint slot once on macOS and Windows instead of on every frame; Windows
  shares each texture handle once rather than duplicating it per frame.
- Show the first frame about 25% sooner on Linux by no longer triggering Chromium's Vulkan driver
  probe, and stop Chromium's background on-device AI benchmark.
- Start Chromium alongside graphics setup and verify the host when it connects.
- Pass bridge requests and responses as structured values: large payloads return about twice as
  fast, and non-ASCII payloads can use the full 1 MiB limit.
- Rework the software paint transport around reusable shared memory, lowering Chromium CPU use, and
  fix HiDPI surface sizing.
- Fix Windows page renderers exiting at startup when `libcef.dll` could not be found; every
  Chromium process now loads it from the runtime by path.
- Stop macOS from asking for the login keychain password: Chromium uses its mock keychain, and the
  runtime probe never touches the user's credential store.
- Check accelerated painting on macOS and Windows runners with the manual Paint check workflow,
  and run Clippy on the macOS and Windows CI jobs.

# Sabine 0.29

- Remove the Wayland layer-shell backend, broker, and public shell-surface API to focus Sabine on
  desktop windows.

- Add software-rendered error details, recent log summaries, an Open logs action, keyboard controls,
  and emergency system notifications when the diagnostic window cannot open.
- Separate development app registrations, browser profiles, and native data paths from production.
  Source installs launch the configured development server and can coexist with production bundles.
- Add manual component updates, production bundle installs, and app/system uninstall commands.
  Force updates bypass soak time while retaining signature, integrity and version checks.
- Pair Windows host launches with the selected CEF bootstrap to prevent crashes after CEF updates.
- Show CLI, installed service and running daemon versions with `sabine -V`.
- Automate release version references, checks, signed commits/tags, and workflow monitoring.

# Sabine 0.28

- Windows shared-texture rendering preserves pixel alignment instead of shrinking the
  sampled frame by one pixel, keeping text and fine details sharp at native resolution.

# Sabine 0.27

- Windows OSR connections switch accepted sockets to blocking reads before authentication,
  preventing startup disconnections when Chromium pauses between messages.
- Windows prepares Chromium resource packs beside its runtime DLLs as well as ICU data.
- Chromium uses D3D11 WARP when the Windows renderer selects a software adapter, including
  virtual machines without GPU acceleration. Hardware adapters retain D3D11, and both paths
  keep shared-texture rendering.
- Accelerated frames dismiss the loading screen when page loading finishes before the
  first shared texture arrives.
- Windows installer checks require the installed app to present a Chromium frame and keep
  its OSR connection alive. Missing resource packs and connection recovery fail validation.

# Sabine 0.26

- Previously downloaded app updates are only offered or installed while their version is newer
  than the installed app. Manually installing a newer app makes an older pending update ineligible.
- Windows prepares ICU data beside the Chromium library before launch, fixing startup crashes
  reporting an invalid ICU data file descriptor.
- Host protocol checks allow up to 30 seconds for cold starts on slower machines and virtual
  machines. Successful checks return immediately.
- Windows package and app release checks require Chromium to render and verify a probe page,
  in addition to checking installation and background-service startup.
- App release workflows accept the application's Rust toolchain and install the dependencies
  needed to build the matching CLI and publish signed update manifests.

Windows MSI cancellation, installation, repair, browser rendering, and uninstall passed on a
native Windows runner. Workspace builds, tests, strict Clippy, and Windows cross-compilation
are required before publishing. The minimum supported app build remains 23.

# Sabine 0.25

Apps built before Sabine 0.23 must be rebuilt before using this shared system. The minimum
supported app build is 23 because the bridge authorization and host protocol changed. Existing app registrations
remain available for updates. macOS releases support Apple Silicon; Intel Mac targets have been
removed. The minimum Rust version is 1.90.

- Windows EXE and MSI installers prepare the shared runtime inside the installer wizard, report
  setup failures, support cancellation and repair, and roll back failed setup. EXE upgrades remove
  obsolete application files while preserving user-created files.
- Windows background processes run without console windows. Native process ownership, shutdown,
  bounded diagnostic logs, and visible startup errors make failed launches easier to diagnose.
- Chromium runs with its sandbox on Linux, Windows, and macOS. Native bridge commands are bound to
  authorized documents, and unsupported permission requests resolve with a denial. Linux provides
  an AppArmor profile command for systems that restrict unprivileged namespaces.
- Rendering follows the active display's refresh rate. Bounded paint queues, shared GPU instance
  lifetime, frame retirement, and device-loss recovery reduce retained resources and idle work.
  Hidden-window hibernation releases Chromium and per-window GPU resources.
- Runtime and application updates use operating-system locks, recoverable publication, validated
  archive extraction, and bounded resumable downloads. App updates remain available when an older
  app cannot use the current shared system. Daemon ownership is serialized across concurrent starts.
- Linux packages have private application payloads, native dependency metadata, and corrected
  desktop registration. Icons are generated in process, including SVG, Windows ICO, and macOS ICNS.
- Apple Silicon bundles use sandbox-compatible CEF launch bundles without modifying the original
  host bundle. URL and document delivery works at startup and in an existing application.
- Guest shortcut, wheel, and download options agree across Rust and JavaScript. The typed package
  includes cancellation, request deadlines, open-URL delivery, and native Save-dialog options.
  Chromium and Firefox native messaging use their respective manifest and registration formats.

Validation covers workspace builds, tests, strict Clippy, Windows cross-compilation, native CEF
rendering and shutdown on all three desktop platforms, Linux package formats, macOS bundles, and
Windows installer cancellation, install, repair, launch, and uninstall. EXE upgrade checks also
verify user-file preservation. Linux runtime checks cover guest lifetime, recovery, sandboxing,
input forwarding, bridge permissions, downloads, hibernation, and concurrent daemon startup.

Native screen-reader integration is not implemented. Linux and macOS browser dialogs use the
system's default ownership. Physical Windows/macOS IME and hybrid-GPU behavior still need device
testing; CI uses hosted machines. macOS distribution signing and notarization remain the app
publisher's responsibility.

The v0.23 and v0.24 tags remain available for source history; neither produced a published release.
Version 0.25 includes the external-host AppArmor correction caught during v0.23 validation and uses
the tested Linux CLI to generate release metadata, avoiding the redundant build that stopped v0.24
publication. Use v0.25 when updating application dependencies.
