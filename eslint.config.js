import functional from "eslint-plugin-functional";
import eslintConfigPrettier from "eslint-config-prettier";

export default [
    functional.configs.stylistic,
    functional.configs.noStatements,
    functional.configs.currying,

    {
        rules: {
            "functional/no-let":                    "error",
            "functional/no-classes":                "error",
            "functional/no-loop-statements":        "error",
            "functional/no-conditional-statements": "error",
            "functional/no-expression-statements":  "error",
            "functional/prefer-readonly-type":      "error",
            "functional/prefer-immutable-types":    "error",

            "prefer-const":          "error",
            "prefer-arrow-callback": "error",
            "func-style":            ["error", "expression"],
            "arrow-body-style":      ["error", "as-needed"],

            "no-var":            "error",
            "no-else-return":    "error",
            "no-useless-return": "error",
            "prefer-template":   "error",
        },
    },
    eslintConfigPrettier,
];
