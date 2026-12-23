package com.gxmesh.app;

/**
 * Standard JNI bridge into the in-process Rust native engine (`libgxmesh.so`).
 *
 * Loading Rust directly via `System.loadLibrary("gxmesh")` keeps the entire local HTTP
 * gateway, streaming downloader, and SQLite vault inside the Android app process with
 * ZERO `ProcessBuilder` / `Runtime.exec()` child-binary execution.
 */
public final class GxNativeBridge {
    private static volatile boolean loaded = false;
    private static volatile String loadError = null;

    static {
        try {
            System.loadLibrary("gxmesh");
            loaded = true;
        } catch (Throwable t) {
            loaded = false;
            loadError = t.toString();
        }
    }

    private GxNativeBridge() {}

    public static boolean isLibraryLoaded() {
        return loaded;
    }

    public static String getLoadError() {
        return loadError;
    }

    public static native String startDaemon(
        String dataDir,
        String vaultRoot,
        int port,
        String deviceName
    );

    public static native void stopDaemon();

    public static native boolean isRunning();
}
