package com.gxmesh.app;

import android.content.Context;
import android.content.Intent;
import android.os.Build;
import java.util.concurrent.atomic.AtomicInteger;

/**
 * Ref-counted tracker across Lane A (Network & Install) and Lane B (Disk & CPU)
 * so GxDaemonService acquires the WakeLock when ANY lane becomes active and
 * releases cleanly ONLY when BOTH lanes return idle or are cancelled.
 */
public final class GxWakeLockBridge {
    private final Context appContext;
    private final AtomicInteger laneAActive = new AtomicInteger(0);
    private final AtomicInteger laneBActive = new AtomicInteger(0);

    public GxWakeLockBridge(Context context) {
        this.appContext = context.getApplicationContext();
    }

    public void onJobStarted(String lane, String title, String detail, int percent) {
        if ("network_install".equals(lane)) {
            laneAActive.incrementAndGet();
        } else {
            laneBActive.incrementAndGet();
        }
        sendProgress(title, detail, percent);
    }

    public void onJobProgress(String title, String detail, int percent) {
        if (totalActive() > 0) {
            sendProgress(title, detail, percent);
        }
    }

    public void onJobFinished(String lane) {
        if ("network_install".equals(lane)) {
            decrementFloorZero(laneAActive);
        } else {
            decrementFloorZero(laneBActive);
        }
        if (totalActive() == 0) {
            Intent intent = new Intent(appContext, GxDaemonService.class);
            intent.setAction(GxDaemonService.ACTION_ALL_IDLE);
            appContext.startService(intent);
        }
    }

    public int totalActive() {
        return laneAActive.get() + laneBActive.get();
    }

    private void decrementFloorZero(AtomicInteger counter) {
        counter.updateAndGet(v -> Math.max(0, v - 1));
    }

    private void sendProgress(String title, String detail, int percent) {
        Intent intent = new Intent(appContext, GxDaemonService.class);
        intent.setAction(GxDaemonService.ACTION_JOB_PROGRESS);
        intent.putExtra(GxDaemonService.EXTRA_TITLE, title);
        intent.putExtra(GxDaemonService.EXTRA_DETAIL, detail);
        intent.putExtra(GxDaemonService.EXTRA_PERCENT, percent);
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            appContext.startForegroundService(intent);
        } else {
            appContext.startService(intent);
        }
    }
}
