import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { defineConfig, type Plugin } from 'vite'
import { svelte } from '@sveltejs/vite-plugin-svelte'

function settingsIndex(): Plugin {
  const id = 'virtual:settings-index'
  const file = fileURLToPath(new URL('./src/components/SettingsView.svelte', import.meta.url))
  return {
    name: 'settings-index',
    resolveId: (source) => (source === id ? '\0' + id : undefined),
    load(source) {
      if (source !== '\0' + id) return
      this.addWatchFile(file)
      const text = readFileSync(file, 'utf8')
      const index: Record<string, string[]> = {}
      for (const part of text.split(/\{(?:#|:else )if current\.id === '/).slice(1)) {
        const section = part.slice(0, part.indexOf("'"))
        const names = [...part.matchAll(/@render (?:toggle|row|group)\(\s*(?:t\()?'((?:[^'\\]|\\.)*)'/g)].map((m) => m[1].replace(/\\(.)/g, '$1'))
        index[section] = [...new Set([...(index[section] ?? []), ...names])]
      }
      return `export default ${JSON.stringify(index)}`
    }
  }
}

export default defineConfig({
  plugins: [settingsIndex(), svelte()],
  clearScreen: false,
  server: {
    port: 5173,
    strictPort: true,
    watch: { ignored: ['**/src-tauri/**'] }
  },
  envPrefix: ['VITE_', 'TAURI_ENV_'],
  build: {
    target: 'es2021',
    sourcemap: false
  }
})
