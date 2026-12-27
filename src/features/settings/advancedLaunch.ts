import { strings } from '../../lib/strings';

const t = strings.settings.advancedLaunch;

/** The core's limits (`launch::advanced`): the form keeps to them, the core decides. */
export const MAX_VARIABLES = 32;
export const MAX_NAME = 64;
export const MAX_VALUE = 1024;
export const MAX_COMMAND = 1024;

/** Names the core refuses (`launch::advanced::BLOCKED`); `*` ends a prefix. */
export const BLOCKED = [
  'LD_*',
  'DYLD_*',
  'JAVA_TOOL_OPTIONS',
  '_JAVA_OPTIONS',
  'JDK_JAVA_OPTIONS',
  'CLASSPATH',
  'JAVA_HOME',
  'PATH',
  'PATHEXT',
  'COMSPEC',
  'SYSTEMROOT',
  'WINDIR',
  'BASH_ENV',
  'ENV',
  'SHELLOPTS',
  'BASHOPTS',
  'PS4',
  'IFS',
  'CDPATH',
  'GLOBIGNORE',
  'GAMEMODERUNEXEC',
  'GLIBC_TUNABLES',
  'VK_LAYER_PATH',
  'VK_ADD_LAYER_PATH',
  'VK_IMPLICIT_LAYER_PATH',
  'VK_ADD_IMPLICIT_LAYER_PATH',
  'VK_INSTANCE_LAYERS',
  'VK_LOADER_LAYERS_ENABLE',
  'VK_ICD_FILENAMES',
  'VK_DRIVER_FILES',
  'VK_ADD_DRIVER_FILES',
  '__EGL_VENDOR_LIBRARY_FILENAMES',
  '__EGL_VENDOR_LIBRARY_DIRS',
  'LIBGL_DRIVERS_PATH',
  'GBM_BACKENDS_PATH',
  'GALLIUM_PIPE_SEARCH_DIR',
  'SDL_DYNAMIC_API',
  'SDL3_DYNAMIC_API',
  'LIBDECOR_PLUGIN_DIR',
  'PIPEWIRE_MODULE_DIR',
  'SPA_PLUGIN_DIR',
  'GIO_EXTRA_MODULES',
  'GTK_MODULES',
  'GTK3_MODULES',
  'GTK_PATH',
  'GTK_EXE_PREFIX',
  'OPENSSL_CONF',
  'OPENSSL_MODULES',
  'OPENSSL_ENGINES',
  'LIBVA_DRIVERS_PATH',
  'VDPAU_DRIVER_PATH',
  'GCONV_PATH',
  'ALSA_CONFIG_PATH',
  'ALSA_CONFIG_DIR',
  'ALSA_PLUGIN_DIR',
  'OPENJ9_JAVA_OPTIONS',
  'IBM_JAVA_OPTIONS',
  'PYTHONPATH',
  'PYTHONSTARTUP',
  'PYTHONHOME',
  'PERL5LIB',
  'PERL5OPT',
  'PERLLIB',
  'RUBYOPT',
  'RUBYLIB',
  'NODE_OPTIONS',
  'NODE_PATH',
  'INST_*',
];

export function blockedName(name: string): boolean {
  const upper = name.toUpperCase();
  return BLOCKED.some((b) => (b.endsWith('*') ? upper.startsWith(b.slice(0, -1)) : upper === b));
}

/** What is wrong with a variable's name, as the player types it; null when nothing. */
export function nameProblem(name: string, others: string[]): string | null {
  const trimmed = name.trim();
  if (trimmed === '') return null;
  if (!/^[A-Za-z_][A-Za-z0-9_]*$/.test(trimmed) || trimmed.length > MAX_NAME) return t.badName;
  if (blockedName(trimmed)) return t.blocked({ name: trimmed });
  if (others.some((o) => o.trim().toUpperCase() === trimmed.toUpperCase())) {
    return t.twice({ name: trimmed });
  }
  return null;
}
