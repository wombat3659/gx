package com.gxmesh.app;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.Service;
import android.content.Context;
import android.content.Intent;
import android.content.pm.ServiceInfo;
import android.os.Build;
import android.os.Environment;
import android.os.IBinder;
import android.os.PowerManager;
import java.io.BufferedReader;
import java.io.File;
import java.io.FileOutputStream;
import java.io.FileReader;
import java.io.PrintWriter;
import java.io.StringWriter;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;

/**
 * Foreground Service, Partial WakeLock manager (`gxmesh:anchor_wakelock`), and
 * native `libgx.so daemon` supervisor for BOTH GxMesh (Android phone) and
 * GxQuest (Meta Quest 3S).
 *
 * Safely starts with app-private writable storage before Android 11+ All-Files
 * permission is granted, and switches seamlessly to `/storage/emulated/0/GxMesh`
 * once `MANAGE_EXTERNAL_STORAGE` is enabled.
 */
public class GxDaemonService extends Service {
    public static final String WAKELOCK_TAG = "gxmesh:anchor_wakelock";
    public static final String CHANNEL_ID = "gxmesh_jobs";
    public static final int NOTIFICATION_ID = 8780;

    public static final String ACTION_START_DAEMON = "com.gxmesh.app.START_DAEMON";
    public static final String ACTION_RESTART = "com.gxmesh.app.RESTART";
    public static final String ACTION_STOP = "com.gxmesh.app.STOP";
    public static final String ACTION_JOB_PROGRESS = "com.gxmesh.app.JOB_PROGRESS";
    public static final String ACTION_ALL_IDLE = "com.gxmesh.app.ALL_IDLE";
    public static final String EXTRA_TITLE = "title";
    public static final String EXTRA_DETAIL = "detail";
    public static final String EXTRA_PERCENT = "percent";

    private PowerManager.WakeLock wakeLock;
    private boolean inForeground = false;
    private volatile boolean keepRunning = false;
    private volatile int supervisorGeneration = 0;

    public static boolean hasAllFilesPermission() {
        return Build.VERSION.SDK_INT < Build.VERSION_CODES.R || Environment.isExternalStorageManager();
    }

    public static File resolveWritableRecvDir(Context ctx) {
        if (hasAllFilesPermission()) {
            File shared = new File(Environment.getExternalStorageDirectory(), "GxMesh");
            if (isDirectoryWritable(shared)) {
                return shared;
            }
        }
        File extPrivate = ctx.getExternalFilesDir(null);
        if (extPrivate != null) {
            File fallback = new File(extPrivate, "GxMesh");
            if (isDirectoryWritable(fallback)) {
                return fallback;
            }
        }
        File internal = new File(ctx.getFilesDir(), "GxMesh");
        internal.mkdirs();
        return internal;
    }

    private static boolean isDirectoryWritable(File dir) {
        try {
            if (!dir.exists() && !dir.mkdirs()) {
                return false;
            }
            File probe = new File(dir, ".gx_write_probe");
            try (FileOutputStream fos = new FileOutputStream(probe)) {
                fos.write('1');
            }
            probe.delete();
            return true;
        } catch (Exception e) {
            return false;
        }
    }

    public static String readLogTail(Context ctx, int maxLines) {
        File logFile = new File(new File(ctx.getFilesDir(), "gx_data"), "daemon.log");
        if (!logFile.exists()) {
            return "(no daemon.log written yet)";
        }
        List<String> lines = new ArrayList<>();
        try (BufferedReader br = new BufferedReader(new FileReader(logFile))) {
            String line;
            while ((line = br.readLine()) != null) {
                lines.add(line);
                if (lines.size() > maxLines) {
                    lines.remove(0);
                }
            }
        } catch (Exception e) {
            return "(failed reading daemon.log: " + e.getMessage() + ")";
        }
        StringBuilder sb = new StringBuilder();
        for (String l : lines) {
            sb.append(l).append('\n');
        }
        return sb.toString();
    }

    private static void appendLog(File logFile, String msg) {
        try (FileOutputStream fos = new FileOutputStream(logFile, true)) {
            fos.write((msg + "\n").getBytes(StandardCharsets.UTF_8));
        } catch (Exception ignored) {
        }
    }

    @Override
    public void onCreate() {
        super.onCreate();
        ensureChannel();
        PowerManager pm = (PowerManager) getSystemService(Context.POWER_SERVICE);
        if (pm != null) {
            wakeLock = pm.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, WAKELOCK_TAG);
            wakeLock.setReferenceCounted(false);
        }
    }

    @Override
    public int onStartCommand(Intent intent, int flags, int startId) {
        if (intent == null) {
            updateNotification("gx Mesh v0.9.8", "Standalone local engine active (:8780)", -1);
            ensureDaemonRunning();
            return START_STICKY;
        }
        String action = intent.getAction();
        if (ACTION_STOP.equals(action)) {
            stopDaemonEngine();
            releaseWakeLockAndExitForeground();
            stopSelf();
            return START_NOT_STICKY;
        }
        if (ACTION_ALL_IDLE.equals(action)) {
            releaseWakeLockAndExitForeground();
            return START_NOT_STICKY;
        }
        if (ACTION_RESTART.equals(action)) {
            updateNotification("gx Mesh v0.9.8", "Switching vault storage (:8780)...", -1);
            stopDaemonEngine();
            ensureDaemonRunning();
            return START_STICKY;
        }
        if (ACTION_START_DAEMON.equals(action)) {
            updateNotification("gx Mesh v0.9.8", "Standalone local engine active (:8780)", -1);
            ensureDaemonRunning();
            return START_STICKY;
        }
        if (ACTION_JOB_PROGRESS.equals(action)) {
            String title = intent.getStringExtra(EXTRA_TITLE);
            String detail = intent.getStringExtra(EXTRA_DETAIL);
            int percent = intent.getIntExtra(EXTRA_PERCENT, -1);
            acquireWakeLock();
            updateNotification(
                title != null ? title : "gx Mesh Job Active",
                detail != null ? detail : "Working...",
                percent
            );
            ensureDaemonRunning();
        }
        return START_STICKY;
    }

    @Override
    public void onDestroy() {
        stopDaemonEngine();
        releaseWakeLockAndExitForeground();
        super.onDestroy();
    }

    @Override
    public IBinder onBind(Intent intent) {
        return null;
    }

    private synchronized void ensureDaemonRunning() {
        if (GxNativeBridge.isLibraryLoaded() && GxNativeBridge.isRunning()) {
            return;
        }
        keepRunning = true;
        final int gen = ++supervisorGeneration;
        Thread starter = new Thread(() -> startInProcessEngine(gen), "gx-inproc-starter-" + gen);
        starter.setDaemon(true);
        starter.start();
    }

    private String resolveDeviceName() {
        String brand = ((Build.MANUFACTURER != null ? Build.MANUFACTURER : "") + " "
            + (Build.BRAND != null ? Build.BRAND : "") + " "
            + (Build.MODEL != null ? Build.MODEL : "")).toLowerCase(java.util.Locale.US);
        if (brand.contains("oculus") || brand.contains("meta") || brand.contains("quest")) {
            return "quest3s";
        }
        String rawModel = Build.MODEL != null ? Build.MODEL.trim() : "";
        if (!rawModel.isEmpty()) {
            StringBuilder clean = new StringBuilder();
            for (int i = 0; i < rawModel.length(); i++) {
                char c = rawModel.charAt(i);
                if (Character.isLetterOrDigit(c) || c == '-' || c == '_') {
                    clean.append(Character.toLowerCase(c));
                } else if (c == ' ' && clean.length() > 0 && clean.charAt(clean.length() - 1) != '-') {
                    clean.append('-');
                }
            }
            String res = clean.toString().replaceAll("^-+|-+$", "");
            if (!res.isEmpty()) {
                return res;
            }
        }
        return "android-phone";
    }

    private void startInProcessEngine(int gen) {
        File dataDir = new File(getFilesDir(), "gx_data");
        if (!dataDir.exists()) {
            dataDir.mkdirs();
        }
        File logFile = new File(dataDir, "daemon.log");
        String deviceName = resolveDeviceName();

        if (!GxNativeBridge.isLibraryLoaded()) {
            appendLog(logFile, "[jni] libgxmesh.so failed to load: " + GxNativeBridge.getLoadError());
            return;
        }

        if (!keepRunning || gen != supervisorGeneration) {
            return;
        }
        File recvDir = resolveWritableRecvDir(this);
        try {
            appendLog(
                logFile,
                "[jni-service] starting in-process libgxmesh.so on 127.0.0.1:8780"
                    + " device=" + deviceName
                    + " allFiles=" + hasAllFilesPermission()
                    + " recvDir=" + recvDir.getAbsolutePath()
            );
            String res = GxNativeBridge.startDaemon(
                dataDir.getAbsolutePath(),
                recvDir.getAbsolutePath(),
                8780,
                deviceName
            );
            appendLog(logFile, "[jni-service] startDaemon result=" + res);
        } catch (Throwable t) {
            StringWriter sw = new StringWriter();
            t.printStackTrace(new PrintWriter(sw));
            appendLog(logFile, "[jni-service] start error: " + sw);
        }
    }

    private synchronized void stopDaemonEngine() {
        keepRunning = false;
        supervisorGeneration++;
        if (GxNativeBridge.isLibraryLoaded()) {
            try {
                GxNativeBridge.stopDaemon();
            } catch (Throwable ignored) {
            }
        }
    }

    private void acquireWakeLock() {
        if (wakeLock != null && !wakeLock.isHeld()) {
            // Bounded safety timeout (4 hours) prevents permanent battery drain on unexpected crash.
            wakeLock.acquire(4L * 60L * 60L * 1000L);
        }
    }

    private void releaseWakeLockAndExitForeground() {
        if (wakeLock != null && wakeLock.isHeld()) {
            wakeLock.release();
        }
        if (inForeground) {
            try {
                stopForeground(STOP_FOREGROUND_REMOVE);
            } catch (Exception ignored) {
            }
            inForeground = false;
        }
    }

    private void ensureChannel() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            NotificationChannel channel = new NotificationChannel(
                CHANNEL_ID,
                "gx Mesh Background Jobs",
                NotificationManager.IMPORTANCE_LOW
            );
            channel.setDescription("Live progress for active Lane A/B transfers, save backups, and RVZ conversions");
            NotificationManager nm = getSystemService(NotificationManager.class);
            if (nm != null) {
                nm.createNotificationChannel(channel);
            }
        }
    }

    private void updateNotification(String title, String detail, int percent) {
        Notification.Builder builder = Build.VERSION.SDK_INT >= Build.VERSION_CODES.O
            ? new Notification.Builder(this, CHANNEL_ID)
            : new Notification.Builder(this);

        builder.setContentTitle(title)
            .setContentText(detail)
            .setSmallIcon(android.R.drawable.stat_sys_download)
            .setOngoing(true);

        if (percent >= 0 && percent <= 100) {
            builder.setProgress(100, percent, false);
        } else {
            builder.setProgress(100, 0, true);
        }

        Notification notif = builder.build();
        if (!inForeground) {
            try {
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                    startForeground(
                        NOTIFICATION_ID,
                        notif,
                        ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC
                    );
                } else {
                    startForeground(NOTIFICATION_ID, notif);
                }
                inForeground = true;
            } catch (Throwable ignored) {
                // Keep service alive even if OS delays foreground promotion
            }
        } else {
            NotificationManager nm = getSystemService(NotificationManager.class);
            if (nm != null) {
                nm.notify(NOTIFICATION_ID, notif);
            }
        }
    }
}
