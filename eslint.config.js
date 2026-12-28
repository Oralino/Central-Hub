// Lint rules for the frontend. Run with `npm run lint`; CI runs it on every PR.
// React hooks: the classic rules only. The plugin's React Compiler rules (set-state-in-effect,
// refs, purity) assume the compiler, which this app does not use.
import js from "@eslint/js";
import reactHooks from "eslint-plugin-react-hooks";
import globals from "globals";
import tseslint from "typescript-eslint";

export default tseslint.config(
  { ignores: ["dist", "src-tauri", "node_modules"] },
  {
    files: ["src/**/*.{ts,tsx}", "scripts/**/*.mjs"],
    extends: [js.configs.recommended, ...tseslint.configs.recommended],
    plugins: { "react-hooks": reactHooks },
    languageOptions: { globals: { ...globals.browser, ...globals.node } },
    rules: {
      "react-hooks/rules-of-hooks": "error",
      "react-hooks/exhaustive-deps": "error",
      "@typescript-eslint/no-unused-vars": ["error", { argsIgnorePattern: "^_", varsIgnorePattern: "^_" }],
    },
  },
  {
    // No middle dots in text people read (UI-RULES.md, Copy). Add folders as T-158 cleans them.
    files: [
      "src/usage/**/*.{ts,tsx}",
      "src/home/**/*.{ts,tsx}",
      "src/extensions/**/*.{ts,tsx}",
      "src/roster/**/*.{ts,tsx}",
      "src/strata/**/*.{ts,tsx}",
      "src/review/**/*.{ts,tsx}",
      "src/jobs/**/*.{ts,tsx}",
      "src/artifacts/**/*.{ts,tsx}",
      "src/providers/**/*.{ts,tsx}",
    ],
    rules: {
      "no-restricted-syntax": [
        "error",
        ...["Literal[value=/\\u00b7/]", "TemplateElement[value.raw=/\\u00b7/]", "JSXText[value=/\\u00b7/]"].map(
          (selector) => ({
            selector,
            message: "No middle dot in UI text: use a comma, brackets, a colon or a new line (UI-RULES.md, Copy).",
          }),
        ),
      ],
    },
  },
);
