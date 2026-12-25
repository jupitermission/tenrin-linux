cmake_minimum_required(VERSION 3.21)
project(tenrin-commandbar VERSION 0.1.0 LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)

find_package(Qt6 6.8 REQUIRED COMPONENTS Core Gui Quick Network)
qt_standard_project_setup(REQUIRES 6.8)

# The shared Tenrin design kit (live Noctalia theme tokens + Lucide icons).
add_subdirectory("${CMAKE_CURRENT_LIST_DIR}/../tenrin-ui" tenrin-ui)

set(COMMANDBAR_CORE_SOURCES
    source/result.h
    source/fuzzy.h source/fuzzy.cpp
    source/calc.h source/calc.cpp
    source/convert.h source/convert.cpp
    source/devtools.h source/devtools.cpp
    source/emoji.h source/emoji.cpp
    source/providers.h source/providers.cpp
)

qt_add_executable(tenrin-commandbar
    source/main.cpp
    source/engine.h source/engine.cpp
    ${COMMANDBAR_CORE_SOURCES}
)
qt_add_qml_module(tenrin-commandbar
    URI Tenrin.CommandBar
    VERSION 1.0
    QML_FILES qml/Main.qml
)
target_include_directories(tenrin-commandbar PRIVATE source)
target_link_libraries(tenrin-commandbar PRIVATE
    Qt6::Core Qt6::Gui Qt6::Quick Qt6::Network tenrin-uiplugin)

install(TARGETS tenrin-commandbar RUNTIME DESTINATION bin)
install(FILES tenrin-commandbar.desktop DESTINATION share/applications)

# Offline unit tests (no display server or network required).
qt_add_executable(tenrin-commandbar-check
    source/check.cpp
    ${COMMANDBAR_CORE_SOURCES}
)
target_include_directories(tenrin-commandbar-check PRIVATE source)
target_link_libraries(tenrin-commandbar-check PRIVATE Qt6::Core Qt6::Network)
