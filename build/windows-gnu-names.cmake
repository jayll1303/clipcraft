# tesseract-rs looks for "<name>.lib" and rustc for "lib<name>.a".
function(clipcraft_name_library target name)
  if(TARGET ${target})
    set_target_properties(${target} PROPERTIES PREFIX "" OUTPUT_NAME "${name}" SUFFIX ".lib")
    install(FILES "$<TARGET_FILE:${target}>" DESTINATION lib RENAME "lib${name}.a")
  endif()
endfunction()

if(CMAKE_CURRENT_SOURCE_DIR STREQUAL CMAKE_SOURCE_DIR)
  cmake_language(DEFER CALL clipcraft_name_library leptonica leptonica)
  cmake_language(DEFER CALL clipcraft_name_library libtesseract tesseract)
endif()
