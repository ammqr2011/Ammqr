import { loadConfig } from './config.mjs';
import { DockerRuntime } from './docker.mjs';
import { SessionManager } from './sessions.mjs';
import { CompatManager } from './compat.mjs';
import { createServer } from './server.mjs';

const log = {
  info: (m) => console.log(new Date().toISOString(), 'INFO ', m),
  warn: (m) => console.warn(new Date().toISOString(), 'WARN ', m),
  error: (m) => console.error(new Date().toISOString(), 'ERROR', m),
};

const cfg = loadConfig();
const runtime = new DockerRuntime(cfg);
const manager = new SessionManager({ cfg, runtime, log });
const compatManager = new CompatManager({ cfg, log });

const v = await runtime.ping();
if (!v) {
  log.error('Docker daemon is not reachable (docker version failed). Refusing to start.');
  process.exit(1);
}
log.info(
  `docker server ${v}; image ${cfg.image}; network=${cfg.network}; maxSessions=${cfg.maxSessions}; warmPool=${cfg.warmPoolSize}; maxUploadMiB=${Math.round(cfg.maxUploadBytes / 1048576)}; compat=${compatManager.isAvailable() ? compatManager.chromeBin : 'unavailable'}`,
);
await manager.init();

const { server, close } = createServer({ cfg, manager, compatManager, log });
server.listen(cfg.port, cfg.host, () => log.info(`bridge broker listening on ${cfg.host}:${cfg.port}`));

let stopping = false;
const stop = async (sig) => {
  if (stopping) return;
  stopping = true;
  log.info(`${sig}: destroying all bottle, warm pool, and compat sessions`);
  close();
  await Promise.all([
    manager.shutdown(),
    compatManager.shutdown(),
  ]);
  process.exit(0);
};
process.on('SIGINT', () => stop('SIGINT'));
process.on('SIGTERM', () => stop('SIGTERM'));
