# La finestra che si apre col dmg (impostazioni di dmgbuild): le posizioni combaciano con background.png.
app = defines["app"]
files = [app]
symlinks = {"Applications": "/Applications"}
icon = "assets/duck.icns"
background = "packaging/macos/background.png"
format = "UDZO"
window_rect = ((200, 160), (660, 448))  # 28 sono la barra del titolo
default_view = "icon-view"
show_toolbar = show_status_bar = show_tab_view = show_pathbar = show_sidebar = False
icon_size = 112
text_size = 13
icon_locations = {"DuckTerm.app": (170, 204), "Applications": (490, 204)}
