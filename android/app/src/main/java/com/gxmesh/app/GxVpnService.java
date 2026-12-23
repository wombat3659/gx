package com.gxmesh.app;

import android.content.Intent;
import android.net.VpnService;
import android.os.ParcelFileDescriptor;
import java.io.IOException;

/**
 * Optional split-tunnel Virtual LAN (`10.77.0.0/16`, MTU 1280) VPN wrapper.
 * Entirely optional — gx v0.9.5 operates 100% standalone on-device without VPN or Shadow PC.
 */
public class GxVpnService extends VpnService {
    public static final String ACTION_VPN_START = "com.gxmesh.app.VPN_START";
    public static final String ACTION_VPN_STOP = "com.gxmesh.app.VPN_STOP";
    public static final String EXTRA_LOCAL_IP = "local_ip";

    private ParcelFileDescriptor tunInterface;

    @Override
    public int onStartCommand(Intent intent, int flags, int startId) {
        if (intent == null) {
            return START_NOT_STICKY;
        }
        String action = intent.getAction();
        if (ACTION_VPN_STOP.equals(action)) {
            stopVpn();
            stopSelf();
            return START_NOT_STICKY;
        }
        if (ACTION_VPN_START.equals(action)) {
            String localIp = intent.getStringExtra(EXTRA_LOCAL_IP);
            if (localIp == null || localIp.isEmpty()) {
                localIp = "10.77.0.3";
            }
            startVpn(localIp);
        }
        return START_STICKY;
    }

    private void startVpn(String localIp) {
        stopVpn();
        Builder builder = new Builder();
        builder.setSession("gx Virtual LAN");
        builder.setMtu(1280);
        builder.addAddress(localIp, 16);
        builder.addRoute("10.77.0.0", 16);
        tunInterface = builder.establish();
    }

    private void stopVpn() {
        if (tunInterface != null) {
            try {
                tunInterface.close();
            } catch (IOException ignored) {
            }
            tunInterface = null;
        }
    }

    @Override
    public void onDestroy() {
        stopVpn();
        super.onDestroy();
    }
}
