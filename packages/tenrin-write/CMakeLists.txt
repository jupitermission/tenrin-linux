cmake_minimum_required(VERSION 3.21)
project(tenrin-write VERSION 0.1.0 LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)

find_package(Qt6 6.8 REQUIRED COMPONENTS Core Gui Quick QuickControls2 DBus Test)
qt_standard_project_setup(REQUIRES 6.8)
add_subdirectory("${CMAKE_CURRENT_LIST_DIR}/../tenrin-ui" tenrin-ui)

qt_add_library(write-core STATIC
    source/fileio.h source/fileio.cpp
    source/markdown.h source/markdown.cpp)
target_include_directories(write-core PUBLIC source)
target_link_libraries(write-core PUBLIC Qt6::Core Qt6::Gui)

qt_add_executable(tenrin-write
    source/main.cpp)
qt_add_qml_module(tenrin-write URI Tenrin.Write VERSION 1.0
    SOURCES source/writer.h source/writer.cpp
    QML_FILES qml/Main.qml)
target_include_directories(tenrin-write PRIVATE source)
target_link_libraries(tenrin-write PRIVATE
    write-core Qt6::Quick Qt6::QuickControls2 tenrin-uiplugin)

install(TARGETS tenrin-write RUNTIME DESTINATION bin)
install(FILES tenrin-write.desktop DESTINATION share/applications)
install(FILES ../../assets/icons/apps/tenrin-write.svg
    DESTINATION share/icons/hicolor/scalable/apps)

enable_testing()
qt_add_executable(tenrin-write-check tests/check.cpp)
target_link_libraries(tenrin-write-check PRIVATE write-core Qt6::Test)
add_test(NAME tenrin-write-check COMMAND tenrin-write-check)
set_tests_properties(tenrin-write-check PROPERTIES ENVIRONMENT "QT_QPA_PLATFORM=offscreen")
