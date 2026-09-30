import js from '@eslint/js';

export default [
    js.configs.recommended,
    {
        files: ['extension/**/*.js', 'tests/**/*.js'],
        languageOptions: {
            ecmaVersion: 2022,
            sourceType: 'module',
            globals: {
                TextEncoder: 'readonly',
                TextDecoder: 'readonly',
                print: 'readonly',
                global: 'readonly',
                log: 'readonly',
            },
        },
        rules: {
            indent: ['error', 4, {SwitchCase: 1}],
            'max-len': ['error', {code: 100, ignoreUrls: true}],
            quotes: ['error', 'single', {avoidEscape: true}],
            semi: ['error', 'always'],
            'no-unused-vars': ['error', {argsIgnorePattern: '^_'}],
        },
    },
];
