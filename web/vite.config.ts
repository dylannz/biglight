import { defineConfig } from 'vite'
import react from '@vitejs/plugin-react'

// In development the server runs separately (cargo run, port 8080).
export default defineConfig({
  plugins: [react()],
  server: {
    proxy: {
      '/api/live': { target: 'ws://localhost:8080', ws: true },
      '/api': 'http://localhost:8080',
    },
  },
})
