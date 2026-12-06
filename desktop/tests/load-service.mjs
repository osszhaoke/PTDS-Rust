import {readFileSync} from 'node:fs';
globalThis.__PTDS_M1_SERVICE_SNAPSHOT = JSON.parse(readFileSync(new URL('./service/m1-frontend-input.json', import.meta.url), 'utf8'));
