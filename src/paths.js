import os from "node:os";
import path from "node:path";

export const APP_DIR = process.env.LUMOS_HOME || path.join(os.homedir(), ".lumos-arcanum");
export const VAULT_PATH = path.join(APP_DIR, "vault");
export const CONFIG_PATH = path.join(APP_DIR, "config.json");
