import { sveltekit } from '@sveltejs/kit/vite';
import tailwindcss from '@tailwindcss/vite';
import { defineConfig, loadEnv } from 'vite';

export default defineConfig(({ mode }) => {
	const env = loadEnv(mode, process.cwd(), '');
	const apiTarget = env.BILI_SYNC_API_TARGET || 'http://localhost:12345';
	const authToken = env.BILI_SYNC_AUTH_TOKEN?.trim();
	const authHeaders = authToken ? { Authorization: authToken } : undefined;

	return {
		plugins: [tailwindcss(), sveltekit()],
		server: {
			proxy: {
				'/api/ws': {
					target: apiTarget,
					ws: true,
					rewriteWsOrigin: true,
					headers: authHeaders
				},
				'/api': {
					target: apiTarget,
					headers: authHeaders
				}
			},
			host: true
		}
	};
});
