import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import tailwindcss from '@tailwindcss/vite';

export default defineConfig({
  plugins: [tailwindcss(), svelte()],
  base: '/',
  build: {
    outDir: 'dist',
    emptyOutDir: true,
    assetsInlineLimit: 4096,
    target: 'es2022',
  },
  server: {
    port: 5173,
    proxy: {
      '/api': 'http://127.0.0.1:8083',
      '/ajax': 'http://127.0.0.1:8083',
      '/cover': 'http://127.0.0.1:8083',
      '/download': 'http://127.0.0.1:8083',
      '/read': 'http://127.0.0.1:8083',
      '/upload': 'http://127.0.0.1:8083',
      '/send': 'http://127.0.0.1:8083',
      '/delete': 'http://127.0.0.1:8083',
      '/metadata_backup': 'http://127.0.0.1:8083',
      '/get_update_status': 'http://127.0.0.1:8083',
    },
  },
});
