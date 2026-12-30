# shellcheck shell=bash disable=SC2154
# mods-11: SDL 2's gamepads for Controllable (our own sdl2.c). Published before it: mods-4,
# where the struct its Java part reads and writes was too short, and mods-7 (sdl2.c as of
# commit 66263fc8), where a pad was read and updated without a lock.
"${cc[@]}" -O2 -Wall -Werror -o "$out/libsdl2.so" "$here/sdl2.c" -ldl
functions libsdl2.so SDL_ 181
