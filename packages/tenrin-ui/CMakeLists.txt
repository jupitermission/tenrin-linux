# tenrin-ui: the design kit Tenrin's own apps share.
# A static QML module, `import Tenrin.UI`, built into
# each app, so every app stays a single binary. An app adds it with
#   add_subdirectory(<repo>/packages/tenrin-ui tenrin-ui)
#   target_link_libraries(<app> PRIVATE tenrin-uiplugin)
# and Q_IMPORT_QML_PLUGIN(Tenrin_UIPlugin) in its main.cpp.

set(TENRIN_REPO "${CMAKE_CURRENT_LIST_DIR}/../.." CACHE PATH "The repository the kit's assets come from")

find_package(Qt6 REQUIRED COMPONENTS DBus)

qt_add_library(tenrin-ui STATIC)
qt_add_qml_module(tenrin-ui
    URI Tenrin.UI
    VERSION 1.0
    OUTPUT_DIRECTORY "${CMAKE_BINARY_DIR}/Tenrin/UI"
    SOURCES source/look.h source/look.cpp
        source/portalfilepicker.h source/portalfilepicker.cpp
    QML_FILES qml/Label.qml qml/KeyHint.qml qml/Icon.qml qml/ListRow.qml qml/TextField.qml
        qml/IconButton.qml qml/KeyButton.qml qml/CheckBox.qml qml/Menu.qml qml/DialogCard.qml
        qml/PathBar.qml qml/FileRow.qml qml/FileTile.qml qml/FooterBar.qml
        qml/PointerMoves.qml qml/WindowMover.qml
)
target_include_directories(tenrin-ui PUBLIC source)
target_link_libraries(tenrin-ui PRIVATE Qt6::Quick Qt6::DBus)

# Built in unchanged: Lucide icons. Colours come live from Noctalia's active
# theme (~/.local/share/tenrin/current/theme/tenrin-ui.json).
file(GLOB TENRIN_UI_ICONS "${TENRIN_REPO}/assets/icons/lucide/*.svg")
qt_add_resources(tenrin-ui "tenrin-ui-icons"
    PREFIX /tenrin-ui/icons
    BASE "${TENRIN_REPO}/assets/icons/lucide"
    FILES ${TENRIN_UI_ICONS}
)
