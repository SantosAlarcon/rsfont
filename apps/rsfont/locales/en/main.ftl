# English strings for RsFont.

app-title = RsFont
app-tagline = Font manager

action-scan = Scan fonts
action-scanning = Scanning…

language-label = Language
theme-label = Theme
theme-system = System
theme-light = Light
theme-dark = Dark

search-placeholder = Search fonts…
filter-format = Format
filter-format-all = All formats
filter-variable = Variable fonts only
results-count = { $count ->
    [one] { $count } font face
   *[other] { $count } font faces
}

column-family = Family
column-style = Style
column-weight = Weight
column-format = Format
column-variable = Variable
column-installed = Installed

value-yes = Yes
value-no = No

table-empty = No fonts match the current filters. Press “Scan fonts” to index your font folders.

detail-title = Font details
detail-empty = Select a font from the list to see its details.
detail-full-name = Full name
detail-postscript = PostScript name
detail-style = Style
detail-weight = Weight
detail-width = Width
detail-format = Format
detail-variable = Variable
detail-axes = Axes
detail-named-instances = Named instances
detail-file = File
detail-face-index = Face index
detail-source = Source
detail-hash = Content hash
detail-diagnostics = Problems found:
detail-unknown = —

preview-title = Preview
preview-presets = Sample
preview-preset-sentence = Sentence
preview-preset-alphabet = Alphabet
preview-preset-numbers = Numbers
preview-sample-placeholder = Type text to preview…
preview-sample-default = The quick brown fox jumps over the lazy dog
preview-sample-alphabet = ABCDEFGHIJKLMNOPQRSTUVWXYZ\nabcdefghijklmnopqrstuvwxyz
preview-sample-numbers = 0123456789 !?&,.;:()[]@#$%^&*+-=/
preview-size = Size
preview-size-suffix = px
preview-reset-axes = Reset axes
preview-empty = Type some text to see a preview
preview-rendering = Rendering preview…
preview-alt = Font preview
preview-axes = Axes
preview-instance = Instance
preview-instance-custom = Custom
axis-wght = Weight
axis-wdth = Width
axis-opsz = Optical size
axis-slnt = Slant
axis-ital = Italic
preview-error-io = File operation failed: { $message }
preview-error-decode = The font file could not be decoded.
preview-error-missing-face = The selected face was not found in the file.
preview-error-source-changed = The font file changed on disk since it was scanned. Scan again.
preview-error-too-large = The preview text is too large to render.

source-user = User fonts
source-system = System fonts
source-custom = Custom folder

dirs-title = Folders
dirs-add = Add
dirs-add-hint = Path to a folder
dirs-remove = Remove

install-section = Install
install-target-user = User (no administrator rights needed)
install-target-system = System (requires administrator rights)
install-button = Install
installing = Installing…
uninstall-button = Uninstall
uninstalling = Uninstalling…

style-normal = Normal
style-italic = Italic
style-oblique = Oblique

installed-title = Installed fonts
installed-empty = Nothing installed yet.

status-initial = Ready. Press “Scan fonts” to index your font folders.
status-scanning = Scanning fonts…
status-scan-complete = Scan finished: { $indexed } new faces in { $files } files, { $removed } removed, { $unchanged } unchanged, { $problems } problems.
status-installed = Installed { $family } into the { $target } folder.
status-uninstalled = Uninstalled { $family }.
status-dir-removed = Folder removed from the scan list.
status-stats = { $files } { $files ->
    [one] file
   *[other] files
} · { $faces } { $faces ->
    [one] face
   *[other] faces
} · { $installs } installed

target-user = User
target-system = System

error-scan = Scan failed: { $message }
error-query = Could not load fonts: { $message }
error-install-elevation = Administrator rights are required to install into the system fonts folder. Run RsFont with elevated privileges and try again.
error-install-already = This font is already installed for that target.
error-install-destination = A file with the same name already exists in the destination folder.
error-install-source-changed = The source font file changed since it was scanned. Scan again.
error-install-source-missing = The source font file no longer exists.
error-install-hash-mismatch = The installed file has changed on disk, so it was not removed.
error-install-cache = Could not refresh the system font cache: { $message }
error-install-io = File operation failed: { $message }
error-worker-unavailable = The background worker stopped unexpectedly. Restart RsFont.
error-dir-missing = That folder does not exist.
error-dir-not-directory = The selected path is not a folder.
error-dir-overlap = That folder overlaps a folder RsFont already scans.
error-generic = Error: { $message }
