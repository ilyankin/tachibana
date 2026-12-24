# SPDX-License-Identifier: GPL-3.0-or-later
cmake_minimum_required(VERSION 3.22.1)
project(hachidori_perf LANGUAGES C CXX)

set(CMAKE_CXX_STANDARD 23)
set(CMAKE_CXX_STANDARD_REQUIRED ON)

# The engine of the pinned Hachidori checkout, built out of tree and left unchanged.
add_subdirectory(${HACHIDORI_DIR}/third_party/hoshidicts hoshidicts)

add_executable(hoshidicts-perf runner.cpp)
target_link_libraries(hoshidicts-perf PRIVATE hoshidicts glaze::glaze)
