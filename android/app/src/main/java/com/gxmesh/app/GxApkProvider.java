package com.gxmesh.app;

import android.content.ContentProvider;
import android.content.ContentValues;
import android.database.Cursor;
import android.database.MatrixCursor;
import android.net.Uri;
import android.os.Environment;
import android.os.ParcelFileDescriptor;
import android.provider.OpenableColumns;
import java.io.File;
import java.io.FileNotFoundException;
import java.io.IOException;

/**
 * Minimal zero-dependency ContentProvider serving APK files strictly from
 * app-private storage or canonical `/storage/emulated/0/GxMesh/` to Android's
 * PackageInstaller.
 */
public class GxApkProvider extends ContentProvider {
    @Override
    public boolean onCreate() {
        return true;
    }

    @Override
    public ParcelFileDescriptor openFile(Uri uri, String mode) throws FileNotFoundException {
        File file = resolveSafeFile(uri);
        return ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY);
    }

    @Override
    public String getType(Uri uri) {
        String path = uri.getPath();
        if (path != null && path.toLowerCase().endsWith(".apk")) {
            return "application/vnd.android.package-archive";
        }
        return "application/octet-stream";
    }

    @Override
    public Cursor query(Uri uri, String[] projection, String selection, String[] selectionArgs, String sortOrder) {
        try {
            File file = resolveSafeFile(uri);
            String[] cols = projection != null
                ? projection
                : new String[]{OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE};
            MatrixCursor cursor = new MatrixCursor(cols, 1);
            Object[] row = new Object[cols.length];
            for (int i = 0; i < cols.length; i++) {
                if (OpenableColumns.DISPLAY_NAME.equals(cols[i])) {
                    row[i] = file.getName();
                } else if (OpenableColumns.SIZE.equals(cols[i])) {
                    row[i] = file.length();
                }
            }
            cursor.addRow(row);
            return cursor;
        } catch (FileNotFoundException e) {
            return new MatrixCursor(new String[0], 0);
        }
    }

    @Override
    public Uri insert(Uri uri, ContentValues values) {
        throw new UnsupportedOperationException("read-only provider");
    }

    @Override
    public int delete(Uri uri, String selection, String[] selectionArgs) {
        throw new UnsupportedOperationException("read-only provider");
    }

    @Override
    public int update(Uri uri, ContentValues values, String selection, String[] selectionArgs) {
        throw new UnsupportedOperationException("read-only provider");
    }

    private File resolveSafeFile(Uri uri) throws FileNotFoundException {
        String rel = uri.getPath();
        if (rel == null || rel.isEmpty()) {
            throw new FileNotFoundException("empty uri");
        }
        if (rel.startsWith("/")) {
            rel = rel.substring(1);
        }
        File candidate = new File("/" + rel);
        try {
            String canonical = candidate.getCanonicalPath();
            String gxRoot = new File(Environment.getExternalStorageDirectory(), "GxMesh").getCanonicalPath();
            String appFiles = getContext() != null ? getContext().getFilesDir().getCanonicalPath() : "";
            File extFilesDir = getContext() != null ? getContext().getExternalFilesDir(null) : null;
            String extFiles = extFilesDir != null ? extFilesDir.getCanonicalPath() : "";
            boolean allowed = canonical.startsWith(gxRoot + File.separator)
                || (!appFiles.isEmpty() && canonical.startsWith(appFiles + File.separator))
                || (!extFiles.isEmpty() && canonical.startsWith(extFiles + File.separator));
            if (!allowed || !candidate.isFile()) {
                throw new FileNotFoundException("disallowed or missing apk: " + canonical);
            }
            return candidate;
        } catch (IOException e) {
            throw new FileNotFoundException(e.getMessage());
        }
    }
}
