/** Electron strips custom Error fields across ipcMain.handle. Preserve the
 * existing IPC envelope; the shared HostProcess already decoded the socket reply. */
export async function invokeHost(host, command, args) {
  try {
    if (!host) throw new Error("dwh-host is not running");
    return { ok: true, result: await host.invoke(command, args) };
  } catch (error) {
    return {
      ok: false,
      message: error instanceof Error ? error.message : String(error),
      errorDetail: error?.errorDetail ?? null,
    };
  }
}
