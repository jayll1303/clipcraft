# Used for Leptonica and Tesseract when Rust builds for windows-gnu; see
# .cargo/config.toml. The Visual C++ build does not need it.

# The sources use M_PI, which MinGW hides in strict C++17.
add_compile_definitions(_USE_MATH_DEFINES)

# tesseract-rs looks for the names Visual C++ gives the static libraries, while
# MinGW builds "libleptonica-1.87.0.dll" and "libtesseract55.a". The targets do
# not exist yet, so rename them once each project is read.
set(CMAKE_PROJECT_INCLUDE "${CMAKE_CURRENT_LIST_DIR}/windows-gnu-names.cmake")
