# shellcheck shell=bash disable=SC2154
# mods-1: the libraries of Distant Horizons 3.3.3 to 3.5.0, under the package names it gives
# them.

zstd 1.6.0-1 b753d79b75a3e4825dbce8e1636afdfc1508967f \
  ac44fde1f06dffe0cfe64f9ccc4fc9479a1441d0b99ea600d84cd160d9358068 dhcomgithubluben/zstd _dh
zstd 1.5.7-12 b1ab612ca2777d6937f418933b5899132517dab3 \
  fdce0bb5f53252a8f8d85759bd6b086716435b3755f6fda14526695b35cae59c dhcomgithubluben/zstd _dh

# ------------------------------------- sqlite-jdbc (Apache-2.0), SQLite (public domain)

jdbc=94c0ea142dccd729c9a56833704743d74602e58c
fetch sqlite-jdbc.tar.gz 779fd9a3f1740e4fd0b68404cc3227e1025ef2f8743b9a89e14f069b11af524b "https://codeload.github.com/xerial/sqlite-jdbc/tar.gz/$jdbc"
fetch sqlite.zip 8a310d0a16c7a90cacd4c884e70faa51c902afed2a89f63aaa0126ab83558a32 https://www.sqlite.org/2026/sqlite-amalgamation-3530200.zip
tar -xzf "$work/sqlite-jdbc.tar.gz" -C "$work"
unzip -q "$work/sqlite.zip" -d "$work"
src="$work/sqlite-jdbc-$jdbc"
amalgamation="$work/sqlite-amalgamation-3530200"
licence sqlite-jdbc "$src/LICENSE"
mkdir "$work/sqlite"
cp "$src/src/main/java/org/sqlite/core/NativeDB.c" "$work/sqlite/"
renamed "$work/sqlite" org/sqlite dh_sqlite Java_org_sqlite Java_dh_1sqlite
# The functions declare themselves: javac's header only repeats them.
echo '#include <jni.h>' > "$work/sqlite/NativeDB.h"
echo 'struct sqlite3; int RegisterExtensionFunctions(struct sqlite3 *db);' > "$work/sqlite/extensions.h"
# SQLite as the project's Makefile puts it together: with its extension functions, which
# every new connection registers, and with its flags.
cp "$amalgamation/sqlite3.h" "$work/sqlite/"
sed 's/sqlite3_api;/sqlite3_api = 0;/' "$amalgamation/sqlite3ext.h" > "$work/sqlite/sqlite3ext.h"
perl -pe 's/^opendb_out:/  if(!db->mallocFailed && rc==SQLITE_OK){ rc = RegisterExtensionFunctions(db); }\nopendb_out:/;
  s/^(static const char \* const sqlite3azCompileOpt.+)$/$1\n  "JDBC_EXTENSIONS",/' \
  "$amalgamation/sqlite3.c" > "$work/sqlite/sqlite3.c"
[ "$(grep -c 'rc = RegisterExtensionFunctions(db)\|^  "JDBC_EXTENSIONS",$' "$work/sqlite/sqlite3.c")" = 2 ]
cat "$src/src/main/ext/extension-functions.c" >> "$work/sqlite/sqlite3.c"
"${cc[@]}" -Os -Wno-incompatible-pointer-types -I"$work/sqlite" -include "$work/sqlite/extensions.h" \
  -DSQLITE_ENABLE_LOAD_EXTENSION=1 -DSQLITE_HAVE_ISNAN -DHAVE_USLEEP=1 \
  -DSQLITE_ENABLE_COLUMN_METADATA -DSQLITE_CORE -DSQLITE_ENABLE_FTS3 \
  -DSQLITE_ENABLE_FTS3_PARENTHESIS -DSQLITE_ENABLE_FTS5 -DSQLITE_ENABLE_RTREE \
  -DSQLITE_ENABLE_PERCENTILE -DSQLITE_ENABLE_STAT4 -DSQLITE_ENABLE_DBSTAT_VTAB \
  -DSQLITE_ENABLE_MATH_FUNCTIONS -DSQLITE_THREADSAFE=1 -DSQLITE_DEFAULT_MEMSTATUS=0 \
  -DSQLITE_DEFAULT_FILE_PERMISSIONS=0666 -DSQLITE_MAX_VARIABLE_NUMBER=250000 \
  -DSQLITE_MAX_MMAP_SIZE=1099511627776 -DSQLITE_MAX_LENGTH=2147483647 \
  -DSQLITE_MAX_COLUMN=32767 -DSQLITE_MAX_SQL_LENGTH=1073741824 \
  -DSQLITE_MAX_FUNCTION_ARG=127 -DSQLITE_MAX_ATTACHED=125 \
  -DSQLITE_MAX_PAGE_COUNT=4294967294 -DSQLITE_DISABLE_PAGECACHE_OVERFLOW_STATS \
  -o "$out/libsqlitejdbc-dh-3.53.2.so" "$work/sqlite/NativeDB.c" "$work/sqlite/sqlite3.c" -lm

functions libzstd-jni_dh-1.6.0-1.so Java_dhcomgithubluben_zstd_ 153
functions libzstd-jni_dh-1.5.7-12.so Java_dhcomgithubluben_zstd_ 148
functions libsqlitejdbc-dh-3.53.2.so Java_dh_1sqlite_ 61
