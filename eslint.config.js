import js from '@eslint/js';
import globals from 'globals';
import reactHooks from 'eslint-plugin-react-hooks';
import reactRefresh from 'eslint-plugin-react-refresh';
import tseslint from 'typescript-eslint';

export default tseslint.config(
  {
    ignores: [
      'dist',
      'dist-admin',
      'dist-site',
      'dist-site-ssr',
      'node_modules',
      'src-tauri',
      'services',
      'docs',
      '.claude',
    ],
  },
  {
    files: ['**/*.{ts,tsx}'],
    extends: [js.configs.recommended, ...tseslint.configs.strictTypeChecked],
    languageOptions: {
      ecmaVersion: 2022,
      globals: globals.browser,
      parserOptions: {
        projectService: true,
        tsconfigRootDir: import.meta.dirname,
      },
    },
    plugins: {
      'react-hooks': reactHooks,
      'react-refresh': reactRefresh,
    },
    rules: {
      ...reactHooks.configs.recommended.rules,
      'react-refresh/only-export-components': ['error', { allowConstantExport: true }],
      // A written type states what a value is meant to be and catches a change of it, so it
      // stays even where TypeScript would infer the same.
      '@typescript-eslint/no-unnecessary-type-annotations': 'off',
      // Rendering upstream or log text as HTML is forbidden by the security policy (doc 07).
      'no-restricted-syntax': [
        'error',
        {
          selector: "JSXAttribute[name.name='dangerouslySetInnerHTML']",
          message: 'Do not render HTML from strings.',
        },
      ],
    },
  },
  {
    // The site's pages are written to HTML at build time (site/scripts/build.mjs): no dev
    // server swaps its components, so modules may mix components and helpers.
    files: ['site/src/**/*.{ts,tsx}'],
    rules: { 'react-refresh/only-export-components': 'off' },
  },
  {
    // A script's name that a move left behind stops only the run that reaches it, such as
    // the translations after a merge: here it fails the pull request.
    files: ['scripts/**/*.mjs', 'site/scripts/**/*.mjs'],
    languageOptions: { globals: { ...globals.node, ...globals.browser } },
    rules: { 'no-undef': 'error' },
  },
  {
    files: ['eslint.config.js'],
    extends: [js.configs.recommended],
    languageOptions: { globals: globals.node },
  },
);
