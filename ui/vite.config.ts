import { defineConfig } from "vite";
import tailwindcss from "@tailwindcss/vite";
import solid from "vite-plugin-solid";
import { viteSingleFile } from "vite-plugin-singlefile";

export default defineConfig(({ mode }) => {
  const input =
    mode === "home"
      ? "home.html"
      : mode === "gshield"
        ? "gshield.html"
        : mode === "downloads"
          ? "downloads.html"
          : mode === "settings"
            ? "settings.html"
            : mode === "permission"
              ? "permission.html"
              : mode === "site-menu"
                ? "site-menu.html"
                : mode === "suggestions"
                  ? "suggestions.html"
                  : mode === "sidebar"
                    ? "sidebar.html"
                    : mode === "island"
                      ? "island.html"
                      : mode === "context-menu"
                        ? "context-menu.html"
                        : mode === "tab-search"
                          ? "tab-search.html"
                          : "toolbar.html";

  return {
    plugins: [tailwindcss(), solid(), viteSingleFile()],
    build: {
      outDir: "dist",
      emptyOutDir: mode === "toolbar",
      target: "es2022",
      minify: "esbuild",
      rollupOptions: {
        input,
      },
    },
  };
});
