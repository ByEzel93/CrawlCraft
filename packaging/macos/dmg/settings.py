# dmgbuild settings for the CrawlCraft disk image: the window, its background and where the app
# and the Applications link sit (matching make-background.swift's layout).
#
# Run from the repository root (dmgbuild reads this file without its path, so paths are relative):
#   dmgbuild -s packaging/macos/dmg/settings.py -D app=path/to/CrawlCraft.app "CrawlCraft <ver>" out.dmg

import os.path

app = defines.get("app", "dist/universal/CrawlCraft.app")  # noqa: F821 (dmgbuild provides it)
here = "packaging/macos/dmg"

format = "UDZO"
filesystem = "HFS+"
files = [app, "NOTICE", "LICENSE-MIT", "LICENSE-APACHE"]
symlinks = {"Applications": "/Applications"}
icon = "assets/app-icon/crawlcraft.icns"

background = os.path.join(here, "background.tiff")
# The content is 660x400 (the background); the height adds the title bar.
window_rect = ((200, 160), (660, 428))
default_view = "icon-view"
show_status_bar = False
show_tab_view = False
show_toolbar = False
show_pathbar = False
show_sidebar = False
show_icon_preview = False

icon_size = 96
text_size = 13
arrange_by = None
icon_locations = {
    os.path.basename(app): (338, 214),
    "Applications": (558, 214),
}
