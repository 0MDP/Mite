# Changes

## 0.1.1, 30 December 2026

- Mite and its installer start on computers without the Visual C++ runtime, too.
- Screen readers such as Narrator tell what is in the window: the picture, the gallery,
  menus, buttons, settings, and messages that come and go.
- Everything can be reached with the keyboard: `Tab` and `Shift+Tab` go from one button to
  the next, `Enter` or `Space` presses it, and the arrow keys move a slider.
- After a crash, Mite offers to report it at the next start. The report opens on GitHub in
  the browser, names no files, and is only sent if you post it there.
- Videos that are empty, incomplete or damaged are called that. Mite no longer sends you to
  the Microsoft Store for them.
- Gallery: going to another tab and back leads to where you were, not to the picture that
  was opened last.
- A picture that opens from the edge of the gallery no longer jumps in front of the buttons
  at first.
- The controls of a video stay in front while it opens, and have no dark frame for a moment.
- Libraries are only loaded from the folder of Windows.
- The files to download have the same names in every release, so links to the latest
  version keep working.

## 0.1.0, 30 December 2026

The first release. These are the changes since the first version of the code.

- Gallery: what lies behind the pictures adapts to them. Dark pictures get a
  soft light glow and a fine outline on dark windows, all others keep their
  shadow; on light windows, white pictures get a stronger one.
- Gallery: the path can be typed or pasted. Click it, or press `Ctrl+L` or
  `Ctrl+V`. A list offers recent folders, the usual ones and drives, and
  completes what is typed (`Tab`).
- Gallery: "All photos" begins with Pictures, Videos, Downloads and Desktop as
  folders to go into.
- Gallery: the picture under the pointer gets a ring at a small distance, which
  can be seen around white pictures too.
- Gallery: every folder remembers which formats it shows. Icons (`.ico`) are
  hidden until switched on, like videos.
- Gallery: a fine line between the timeline and the pictures.
- Settings: the shadows and the light behind pictures can be switched off.
- The button that leads to the gallery has an outline and a larger icon.
- Settings: the version and a link to Icons8, whose icons are now part of the
  repository under their own licence.
- New icons for home, more, zoom, sound, "Open with", closing, full screen,
  playing, scanning text, information, slideshow, printing, search, one folder up
  and the buttons above the gallery.
- Gallery: the box for subfolders has three states: off, one level down (with
  the folders that are left below it) and all the way down.
- Filmstrip: its ends turn to frosted glass like that of the menus and then
  into the window, instead of only getting darker. The card has a faint shadow.
- Gallery: the timeline is an even scale with longer lines for months and years.
  They rise in a wave around the marker and the pointer.
- Gallery: pictures get a short soft shadow where they are cut off at the top
  and the bottom.
- The icon of the application is larger and rounder.
- Buttons lie in groups on common plates, around a picture as well as above the
  gallery. The name of the file has a plate too, "1:1" looks like a button, and
  "Open with" is an icon without a label.
- Settings: the buttons around a picture can float on it instead, together on
  one bar that goes when the pointer rests. File info, text recognition,
  printing and "Open with" are in its menu then.
- The corners of the picture are slightly round, unless this is switched off in
  the settings.
- Settings: they scroll if the window is too low for all of them.
- Videos next to the current file are opened in advance and begin at once.
  There is no gap between the thumbnail of a video and its first frame.
- The picture is as far from the buttons above it as from what is below.
- The floating bar: "Edit" is only an icon, the menu of the zoom has a slider,
  and an arrow or `H` puts the bar away and brings it back.
- The icon of the sound shows how loud it is. New icons for rotating and sharing.
- The controls of a video go when the pointer rests, or leaves the video. On the
  floating bar they are part of it, and are put away together with it.
- The floating bar: filmstrip and slideshow are in its menu, the arrow that
  brings it back is translucent, and long names end in the middle of the window.
- Thumbnails in the gallery and the filmstrip have a menu under the right mouse
  button: open, show in File Explorer, copy, copy as path, properties, delete.
- Gallery: narrow videos are marked too, without their length.
- Notices look like the other bars, with a soft blur around them, and never cover
  any of them.
- The controls of a video go while it plays too, not only while it is paused.
  Everything else that waits for a moment, like notices, no longer waits for the
  video either.
- Settings: folders can be left out of the gallery with everything inside, also by
  the right mouse button on a folder. The line below the heading says how many
  files and folders are hidden.
- Settings: videos can wait until they are started, and there is a default volume.
  A video that was made louder or quieter keeps its own volume.
- Settings are in sections by what they are about.
- The bar below a video is longer for longer videos.
- Filmstrip: whole pictures, if the gallery shows them whole ("River"). Very
  narrow and very wide ones are cut off.
- New icons for folders and for the menus of thumbnails.
- The gallery with all pictures is there at once on start: it first shows what was
  found the last time, and looks for changes meanwhile. The window appears with
  thumbnails in it.
- Filmstrip: the same shadow or light behind pictures, thin outline and ring as in
  the gallery.
- Text recognition works on a video too: it pauses, and the frame is read.
- Gallery: `Ctrl`+click picks several files. Copying, copying paths, deleting and
  the menu of the right mouse button are about all of them then.
- Files can be dragged to other programs from the gallery, the filmstrip and the
  picture itself (while it is not enlarged).
- The timeline follows the pointer smoothly while a menu is open.
- Gallery: "All photos" leads to the drives and USB sticks too.
- Gallery: in the folder of the user, the usual folders and those that changed last
  come first, apart from all others. Folders are sorted like the pictures.
- The right mouse button opens a menu on the picture and on videos.
- Pictures can be saved in another format (JPEG, PNG, TIFF, BMP), quality and size,
  in place of the original or as a copy. A preview shows what comes out, and how
  large the file will be. A replaced original goes to the Recycle Bin.
- Filmstrip: `Ctrl`+wheel makes the pictures larger or smaller.
- Buttons at the sides of the window are as far from its edge as from the top.
- New icons for settings, playing, pausing, adding and ticks.
- Visual search: Google, Yandex or Bing look for the picture, or for the frame of a
  video, in the browser. Nothing is sent before one of them is chosen.
- Pictures and videos can be shown on a TV: with Google Cast (Chromecast, Android
  TV, Google TV) and on DLNA devices. The TV follows when one leafs, pauses or
  goes to another moment. For wireless displays (Miracast) the list of Windows
  opens. Not tried with real devices yet.
- Menus that lead to another one open it beside them.
- Filmstrip: a small handle at its upper edge changes its height.
- Gallery: pictures can be made half as large as before.
- A button leads to the page where problems are reported.
- File Explorer shows files that open with Mite as a sheet with its icon.
- The information about a file is in groups like the settings, with the brightness
  of the picture, both dates, proportions, flash, exposure compensation and the
  place, which opens on a map. A click copies a value or shows the folder.
- Deleting several files has to be confirmed, unless this is switched off there or
  in the settings. `Ctrl+Z` brings back what was deleted last.
- File info: the panel can be made wider or narrower by its left edge, the camera's
  settings take two rows if one is too narrow, and the folder stands out more.
- Filmstrip: GIFs play in it if videos begin by themselves, and videos show their
  length. Its handle is smaller and closer to the corner.
- Saving in another format: the preview can be enlarged with the wheel and moved.
- Gallery: small pictures are closer together and less round, large ones the other
  way round. Selected ones are marked with a rounded square.
- Menus: a submenu closes when the pointer goes elsewhere, and other items light up
  while it is open.
- Drawing on a picture: a button in its lower left corner unfolds a brush, a
  marker, a laser pointer whose trail fades, an eraser for what was drawn,
  thickness and colours. Every step can be undone. A bright button at the top
  saves the picture with the drawing: over the original (which goes to the Recycle
  Bin), as a copy or in another format. Closing asks if something is not saved.
- Damaged pictures: a large icon, the reason, and a button that tries to recover
  what is left of a JPEG or PNG. The result can only be saved as a copy.
- Videos without a picture play like others, with controls, and say so.
- File info: while a video plays, the chart of its colours follows it, and another
  one shows how loud which notes are.
- Gallery: scrolling fast through thousands of files no longer stops for moments.
- Gallery: coming back from a file, it is at the same place as before.
- Gallery: the name of a file appears if the pointer rests on it.
- Gallery: dragging with `Shift` picks everything between two files.
- Gallery: the marks of videos are centred, and get smaller and closer to the
  corner with small thumbnails.
- New icons for fitting the picture into the window and for saving.
- Drawing: the button that opens the tools has the shape and the place of the one
  below it, and is only there while the pointer is on the picture. The thickness
  has a number. `Ctrl+C` copies the picture with the drawing, and `Esc` forgets
  the drawing after asking; a second `Esc` leads back to it.
- The buttons for saving have a label and let some of the window's colour through.
- Videos can be repeated (`L`): the same one, or all videos of the folder. Their
  controls lie on one plate, in three groups.
- Videos that wait for being started hide the sign for that while one seeks.
- Visual search is not offered for damaged pictures and files with only sound.
- File info: both charts have a heading and labels, a wider panel shows more steps
  instead of wider ones, and where all three colours meet, the chart is grey.
- Gallery: the marks of videos are of the same size on all pictures. Without room
  for the length, the mark is in the middle of the picture.
- A single file has no buttons for the filmstrip and the slideshow. Files with
  only sound have none for the slideshow, text recognition and zooming either.
- The buttons on the side of the mouse lead from a picture back to the gallery,
  and forward to that picture again.
- Drawing: closing the tools asks before the drawing is forgotten. That question
  and the one when the window is closed go to the picture they are about, for one
  after the other.
- Settings: the language, the size of everything and the size of the texts.
- Editor: "Edit" opens an editor of our own for pictures. Everything is turned
  up and down on one scale below the picture. A histogram and the steps one has taken are on the right; any
  step can be gone back to.
- Editor: cropping, straightening and mirroring; light and colour; eight looks;
  colours taken from another photo; drawing; hiding faces, texts or any part
  behind pixels, blur or black; before and after side by side, or by holding
  Space.
- Editor: faces are found by a small model that is part of Mite, also turned,
  close together or in a crowd, and each gets an oval of its own. While something
  is worked on, light runs around the picture.
- Editor: erasing objects and changing the background on this computer. The
  models are only downloaded when one agrees to it, from the fastest server that
  answers, with a card that shows how far it is. The settings can delete them.
- The same edits can be applied to many pictures: copy them in the editor, then
  use the menu under the right mouse button in the gallery.
- The original of an edited picture is kept, and can be returned to even after
  saving several times.
- Settings: the button for quick drawing on a picture can be hidden.
- Text in pictures: the first time, Mite offers a better model for it (more
  languages, turned text, exact signs) and one for formulas. Without them, Windows
  reads the text as before.
- Text in pictures: lines are joined to paragraphs. The rest of the picture gets a
  little darker, each paragraph has a fine frame, and a click copies it. Text can
  be selected on the picture (a double click takes a word, `Ctrl+A` everything),
  and all of it can be copied as Markdown.
- Text in pictures: while it is shown, `Ctrl+C` only copies text and the wheel only
  zooms. Switches, arrows and other small signs are not taken for letters any more.
- Formulas are also found on dark pictures, on pages that lie on their side and in
  the middle of Russian text. They come after the text, which can be used meanwhile.
- QR codes in photos and paused videos are framed. A card beside them shows where
  they lead and opens it; only links to web pages are opened, the rest is copied.
  The icon of the site is only loaded if that is switched on in the settings.
- Videos are about equally loud (EBU R 128). Mite measures the current one and
  those next to it, and remembers the result. Nothing gets louder than it is in
  the file. This can be switched off in the settings.
- Settings: every model can be downloaded and deleted on its own.
- Settings: several open windows do not undo each other's changes any more, which
  could make hidden folders appear again.
- Gallery: the search also finds pictures by what they show, described in your own
  words and in many languages, such as "dog on the beach". The first time, Mite
  offers to download the model for it. It then looks at the pictures of the gallery
  in the background, once, and only on this computer. Without the model, names are
  searched as before.
- Gallery: a button beside the search field switches AI search on and off.
- AI search: before pictures are looked at for the first time, Mite asks which
  folders to hide, whether to begin now or later, and how much of the processor to
  use. A card shows how many files are done. The speed can be changed in the settings.
- What lights up on buttons is smaller, as far from the corners of the plate as from
  its sides, and a press spreads from the pointer.
- Many texts are shorter and more to the point.
- Gallery: AI search also finds text on pictures: receipts, screenshots,
  documents. Results come in groups: by name, by text, by content. Both parts can
  be chosen when it is switched on, and in the settings. What was read stays on
  this computer and is deleted when the search by text is switched off.
- Gallery: a tab with similar photos. The best one of each group is marked;
  "Keep the best one" moves the others to the recycle bin, "Select duplicates"
  chooses them all. "Find similar photos" is in the menu of a picture.
- AI search: up to 99 new pictures are scanned without a question, with the
  speed chosen last. A sign beside the button for reporting a bug turns while that
  goes on; a click on it shows how far it is.
- Settings a newer version wrote are no longer lost when an older one is opened.
- QR codes: small ones, light ones on a dark background, and those without a white
  margin are read too.
- Gallery: the filter can leave out icons, which are pictures of up to 128 × 128
  pixels in any format. The size can be changed there.
- AI search: what was found by text is sorted like everything else. Files with
  words that are only similar are shown if no file has the exact ones. The headings are
  larger and stay on screen while one scrolls through what belongs to them.
- Text in fields can be selected with the mouse and with `Shift`, a double click
  takes a word, and `Ctrl+C` and `Ctrl+X` work.
- Similar photos: selecting and deleting them comes with a warning that they were
  chosen automatically. Mite always asks before it deletes them.
- Where several things can be chosen, there are boxes with a tick.
- Models: all but the ones for formulas can also be downloaded from ModelScope if
  Hugging Face cannot be reached.
- AI search: text on pictures is scanned two to four times as fast. The graphics
  card helps with it if it is quick enough, and the processor has less to do.
- AI search: other words that only look similar are not found any more. Other
  endings of the same word still are.
- Text recognition: Russian and other Cyrillic text is read with a newer model,
  with less than half as many mistakes, and scanned faster still. It replaces the
  old one by itself.
- AI search: new pictures are scanned only once somebody searches in the gallery,
  not when a picture is opened. This also goes for the text on them.
- Gallery: a tab with the people who are on several pictures. Click a face for
  all pictures of that person, and give them a name to find them with the
  search. The same name for two of them makes them one. Faces and names stay on
  this computer.
- Gallery: the heading that stays on screen is in line with the pictures, which
  go under it with a shadow.
- Icons: their size is in the settings now. Switching them on or off does the same
  with `.ico` files, which can still be switched on their own.
- Similar photos: the buttons say that files go to the recycle bin.
- People: animals, drawings and blurred faces do not end up among them any more, and
  others hardly ever get into somebody's pictures. Pictures with faces are scanned
  once more for that, by themselves.
- People: a button leads back to all of them. The menu of a person can hide them;
  "Hidden" beside the tabs shows those who are, and brings them back.
- People: whoever is known has a frame on the open picture. Point at it for the name,
  and click that for all their pictures. This can be switched off in the settings.
- Text recognition: English, other European languages, Chinese and Japanese are read
  with a newer model, which replaces the two old ones by itself. Scanning such text
  is faster.
- The menu of an open picture has "Show in File Explorer".
- Settings: files can be deleted permanently instead of going to the recycle bin.
  Mite then always asks first.
- The buttons on the side of the mouse also lead from the pictures of a person to
  all people, from any tab to all photos, and forward again.
- Buttons on a common plate are as far from each other as from its edge.
- People: only the round picture itself reacts to the pointer, and names are larger
  and bolder.
- A tab "Map" in the gallery shows pictures where they were taken. Those close to each
  other lie on one pile, which parts when coming closer; a click on a pile shows its
  pictures as a gallery. The information about a picture opens this map, too. The map
  comes from openfreemap.org, only after you agree, and can be switched off again,
  which also deletes what was downloaded.
- A welcome window sets up language, font, sizes, background, buttons, downloads and
  icons step by step, with everything to be seen at once. "I want everything as usual"
  skips all of it except the question about the icons. It opens at the first start, from
  the settings, and with `mite.exe --welcome`.
- The icons by Icons8 are in a file of their own next to the program, `mite.icons`, and
  are used once their terms are accepted. Without that Mite deletes the file and shows
  the icons of Windows. This can be changed in the settings at any time.
- The font of the interface can be chosen.
- The window can be light, dark or like Windows, whatever Windows itself is. This is
  chosen in the welcome window or in the settings.
- Welcome window: everything is larger, the first page has a logo, and the window in
  miniature has every button of a real one. Beside the fonts and sizes it shows the
  information about a photo in its real size, beside the downloads a gallery.
- The button for quick drawing is off unless one switches it on.
- The models have names that say what they are for.
- Accent colours that could hardly be read on a light or a dark window are adjusted.
- The settings take up the whole window. What they are about is on the left, and a
  window in miniature shows at once what comes of a choice. `Ctrl+,` opens them, the
  arrow keys lead from one topic to the next, `Esc` closes them.
- New settings: animations (like Windows, on or off), how long a slideshow shows each
  photo, whether small pictures are enlarged, whether the first photo follows the last
  one, and a reset of all settings.
- Animations: a photo grows out of its place in the gallery and goes back there, the
  gallery fills up row by row, and photos slide to their new places when it is zoomed.
  The way back to the top and to another date is a quick ride. Menus unfold, buttons and
  switches light up and give way, sliders glide, the drawing tools slide out.
- Messages drop in from above, show how long they are going to stay, and leave to the
  right. The pointer keeps them there; the cross sends them away.
- Photos are printed from a window of Mite's own. It shows the sheet as it will come
  out, and has printer, paper, quality, orientation, copies, size and margins. Several
  small photos share a sheet, and drawings are printed as well.
- Going from the photos to people, look-alikes or the map moves the page over instead of
  dissolving it. Opening a photo is quicker and livelier, and its shadow goes with it.
- The gallery does not build itself up again when one comes back from a photo.
- The back button of the mouse returns to the gallery one has come from, not always to
  the folder above. The forward button goes the same way again.
- Full screen and slideshows begin without a jump, while the background turns black.
- The panel with recognised text looks like the information about a file: paragraphs on
  plates, a tick on what was copied, and a light that runs over the photo meanwhile.
- The editor moves, too: tools, cropping, turning, the history and before/after.
- Mite installs itself, for one user and without administrator rights: into the Start
  menu, the programs that open pictures and videos, and the list of installed programs,
  from where it can be removed. A portable copy keeps everything in its own folder.
- Settings: Mite can be made the program that opens pictures and videos.
- Printing has fast, standard and high quality, shades of grey and printing to the edge,
  and remembers the printer.
- Text recognition no longer cuts off the first and last letters of long lines, finds
  very large letters, and reads letters like é in Latin texts.
- The forward button of the mouse returns to the photo, whatever tab was open before it.
- Opening a photo from the gallery is a little calmer.
- The networks of the editor give their memory back after a minute. The one that cuts out
  the background held up to 12 GB of the graphics card until Mite was closed.
- Builds for Windows on ARM, and packages made by GitHub Actions.
- Updates: Mite looks for a newer version once a day, offers it on a card and replaces
  itself. The settings can have it do that on its own, or never.
- The release workflow can have the files signed by SignPath.
