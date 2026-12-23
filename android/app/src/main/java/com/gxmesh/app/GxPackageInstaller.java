package com.gxmesh.app;

import android.content.Context;
import android.content.Intent;
import android.net.Uri;
import android.os.Build;
import android.provider.Settings;
import java.io.File;

/**
 * Installs standalone APKs (and triggers native uninstall prompts) for both
 * GxMesh (Android phone) and GxQuest (Meta Quest 3S).
 *
 * Checks Android 8+ "Install unknown apps" permission first so APK install
 * never silently fails.
 */
public final class GxPackageInstaller {
    public static final String ACTION_INSTALL_RESULT = "com.gxmesh.app.INSTALL_RESULT";

    private GxPackageInstaller() {}

    public static String installApk(Context ctx, String apkPath) {
        if (apkPath == null || apkPath.trim().isEmpty()) {
            return "missing_file";
        }
        File apk = new File(apkPath);
        if (!apk.isFile()) {
            return "missing_file";
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O
                && !ctx.getPackageManager().canRequestPackageInstalls()) {
            try {
                Intent perm = new Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES);
                perm.setData(Uri.parse("package:" + ctx.getPackageName()));
                perm.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
                ctx.startActivity(perm);
            } catch (Exception ignored) {
            }
            return "permission_required";
        }
        try {
            String canonical = apk.getCanonicalPath();
            String authority = ctx.getPackageName() + ".files";
            Uri uri = new Uri.Builder()
                .scheme("content")
                .authority(authority)
                .path(canonical)
                .build();
            Intent intent = new Intent(Intent.ACTION_VIEW);
            intent.setDataAndType(uri, "application/vnd.android.package-archive");
            intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION | Intent.FLAG_ACTIVITY_NEW_TASK);
            ctx.startActivity(intent);
            return "launched";
        } catch (Exception e) {
            return "error:" + e.getMessage();
        }
    }

    public static void uninstallPackage(Context ctx, String packageName) {
        if (packageName == null || packageName.isEmpty()) {
            return;
        }
        Intent intent = new Intent(Intent.ACTION_DELETE);
        intent.setData(Uri.parse("package:" + packageName));
        intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
        ctx.startActivity(intent);
    }
}
