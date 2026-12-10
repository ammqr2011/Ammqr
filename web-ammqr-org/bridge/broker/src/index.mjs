import { loadConfig } from './config.mjs';
import { DockerRuntime } from './docker.mjs';
import { SessionManager } from './sessions.mjs';
import { createServer } from './server.mjs';

const log = {
  info: (m) => console.log(new Date().toISOString(), 'INFO ', m),
  warn: (m) => console.warn(new Date().toISOString(), 'WARN ', m),
  error: (m) => console.error(new Date().toISOString(), 'ERROR', m),
};

const cfg = loadConfig();
const runtime = new DockerRuntime(cfg);
const manager = new SessionManager({ cfg, runtime, log });

const v = await runtime.ping();
if (!v) {
  log.error('Docker daemon is not reachable (docker version failed). Refusing to start.');
  process.exit(1);
}
log.info(`docker server ${v}; image ${cfg.image}; network=${cfg.network}; maxSessions=${cfg.maxSessions}`);
await manager.init();

const { server, close } = createServer({ cfg, manager, log });
server.listen(cfg.port, cfg.host, () => log.info(`bridge broker listening on ${cfg.host}:${cfg.port}`));

let stopping = false;
const stop = async (sig) => {
  if (stopping) return;
  stopping = true;
  log.info(`${sig}: destroying all sessions`);
  close();
  await manager.shutdown();
  process.exit(0);
};
process.on('SIGINT', () => stop('SIGINT'));
process.on('SIGTERM', () => stop('SIGTERM'));
