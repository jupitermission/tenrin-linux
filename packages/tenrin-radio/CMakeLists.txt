cmake_minimum_required(VERSION 3.21)
project(tenrin-radio VERSION 0.1.3 LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)

find_package(Qt6 6.8 REQUIRED COMPONENTS Core Gui Quick Multimedia Network)
qt_standard_project_setup(REQUIRES 6.8)

# The design kit, built into this one binary.
add_subdirectory("${CMAKE_CURRENT_LIST_DIR}/../tenrin-ui" tenrin-ui)

qt_add_executable(tenrin-radio
    source/main.cpp
    source/radio.h source/radio.cpp
    source/stations.h source/stations.cpp
    source/spectrum.h source/spectrum.cpp
    source/reason.h source/reason.cpp
)
qt_add_qml_module(tenrin-radio
    URI Tenrin.Radio
    VERSION 1.0
    QML_FILES qml/Main.qml qml/Equaliser.qml
)
target_include_directories(tenrin-radio PRIVATE source)
target_link_libraries(tenrin-radio PRIVATE
    Qt6::Core Qt6::Gui Qt6::Quick Qt6::Multimedia Qt6::Network tenrin-uiplugin)

install(TARGETS tenrin-radio RUNTIME DESTINATION bin)
install(FILES tenrin-radio.desktop DESTINATION share/applications)

# Radio's own checks (source/check.cpp): no window, sound card or network.
qt_add_executable(tenrin-radio-check
    source/check.cpp source/radio.h source/radio.cpp source/stations.cpp
    source/spectrum.cpp source/reason.cpp)
target_include_directories(tenrin-radio-check PRIVATE source)
target_link_libraries(tenrin-radio-check PRIVATE Qt6::Core Qt6::Qml Qt6::Multimedia Qt6::Network)
