# Using Comics

## Reading

| Action | Result |
|---|---|
| Tap | Next page or spread |
| Swipe left / right | Next / previous page |
| Drag | Move around the page when it's larger than the screen |
| Pinch | Zoom in until the next tap; with Crop open, set the crop |
| Drag with Crop open | Move the cropped page |
| Long press | Open the toolbar at the bottom |
| Two-finger tap, right click | Open or close the toolbar |
| → ↓ PageDown Space / ← ↑ PageUp | Next / previous page |
| Home / End | First / last page |
| Escape | Back to the library |

On a page wider than the screen, a sideways drag first moves to the page's
edge, and a swipe from there turns it.

### Zoom

Pinch the page to look closer at a detail, up to 4×, and drag to look
around. It stays zoomed until you tap, which zooms back out without turning
the page. Swiping is off until then.

### Toolbar

The toolbar has Prev and Next, fit width or height, Crop and Library. In
landscape it adds one or two pages, and in two-page mode a switch for which
pages pair up (the cover alone, or paired with the next page). Entries that
can't be used in the current orientation are hidden.

It stays open until you tap its **×**, tap with two fingers or right-click.

### Crop

**Crop** cuts away the white margins around the pages. It opens a second
bar, and while that is open, pinching sets how far the pages are zoomed in,
up to 150%, and dragging chooses which part is kept, as far as the zoom
leaves room for. **Reset** shows the whole page again. Tap **Crop** again to
go back to reading.

Portrait and landscape each keep their own crop and fit, remembered across
starts. In a two-page spread each page is zoomed inside its own half, so the
margins at the spine go too.

## The library

Collections are your folders, and subfolders nest as deep as they go. Each
shows as a tile with four of its covers, its book count and how many are
read. A folder holding a single book shows as just the book, and folders
without comics are hidden.

- Tap a folder to open it and a cover to read it.
- The path at the top (`Comics › Mike Mignola › Abe Sapien`) takes you back
  up, and so does Escape.
- The folder tree is on the left in landscape and behind **☰** in portrait.
  The arrows beside folders show or hide their subfolders.
- To reorganize, move files in your file manager, then tap **refresh** (the
  circling arrows).
- The corners button switches between fullscreen and a window. The app
  always starts fullscreen.
- The power button, or Escape at the top, quits.

### Covers and progress

A book you've started has a progress bar along its cover's bottom edge, and
a finished one a **✓**. Tap the **✕** beside the bar, or the **✓**, to mark
the book unread again.

An EPUB shows the cover image its metadata names, since its first page is
often blank. A book with no usable cover (it fails to render, or comes out
blank) shows its title on white instead.

### Choosing folders

The gear button opens **Settings**. Type a path such as `~/Comics` and press
Enter or **Add**; the bin icon removes a folder from the list. With several
folders, each is a collection at the top.

Folders given on the command line are used for that run only:
`comics ~/Comics ~/Manga`.

## Where files are kept

| | |
|---|---|
| `~/.config/comics/folders.txt` | The folders from Settings, one per line. Before it exists, `~/Dokumente/comics`. |
| `~/.config/comics/progress.txt` | The last page read in each book. |
| `~/.config/comics/zoom.txt` | Fit width or height, and the crop zoom and offset, for portrait and for landscape. |
| `~/.cache/comics/` | Cover thumbnails and unpacked CBR files. |

The flatpak keeps its own, in `config/comics/` and `cache/comics/` under
`~/.var/app/io.github.LuisAyuso.comics/`. To take your settings and progress
along from a normal install:

```sh
mkdir -p ~/.var/app/io.github.LuisAyuso.comics/config
cp -r ~/.config/comics ~/.var/app/io.github.LuisAyuso.comics/config/
```
