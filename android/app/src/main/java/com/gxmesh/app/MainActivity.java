package com.gxmesh.app;

import android.annotation.SuppressLint;
import android.app.Activity;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageInfo;
import android.content.pm.PackageManager;
import android.graphics.Color;
import android.graphics.Insets;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.provider.Settings;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.view.Window;
import android.view.WindowInsets;
import android.webkit.JavascriptInterface;
import android.webkit.RenderProcessGoneDetail;
import android.webkit.ValueCallback;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceRequest;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.Button;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;
import java.io.File;
import java.util.Locale;

/**
 * MainActivity hosting the local `http://127.0.0.1:8780` WebView and `window.GxAndroid`
 * bridge for both GxMesh (Android phone) and GxQuest (Meta Quest 3S).
 *
 * Enforces Android 15/16 edge-to-edge WindowInsets padding, renders the engine startup
 * splash as a native Android overlay (never polluting WebView's back stack!), recovers
 * cleanly from WebView renderer kills / background daemon stops on resume, routes external
 * OAuth/GitHub URLs safely to Chrome Custom Tabs, and supports native file pickers.
 */
public class MainActivity extends Activity {
    public static final String APP_VERSION = "0.9.8";
    private static final int FILE_CHOOSER_REQUEST_CODE = 8781;
    private final java.util.concurrent.ScheduledExecutorService healthExecutor = java.util.concurrent.Executors.newSingleThreadScheduledExecutor();
    private volatile boolean healthPollRunning = false;

    private WebView webView;
    private FrameLayout splashOverlay;
    private TextView splashStatusView;
    private TextView splashDiagView;
    private LinearLayout splashActionRow;
    private ValueCallback<Uri[]> filePathCallback;
    private boolean isQuestDevice;
    private boolean hadAllFilesPermission;
    private volatile boolean initialGatewayLoaded = false;
    private String defaultRoute;

    private boolean detectQuestHardware() {
        String brand = ((Build.MANUFACTURER != null ? Build.MANUFACTURER : "") + " "
            + (Build.BRAND != null ? Build.BRAND : "") + " "
            + (Build.MODEL != null ? Build.MODEL : "")).toLowerCase(Locale.US);
        if (brand.contains("oculus") || brand.contains("meta") || brand.contains("quest")) {
            return true;
        }
        int swDp = getResources().getConfiguration().smallestScreenWidthDp;
        return getPackageName().contains("quest") && swDp >= 600;
    }

    private int dp(int value) {
        float density = getResources().getDisplayMetrics().density;
        return Math.round(value * density);
    }

    private FrameLayout buildNativeSplashOverlay() {
        FrameLayout overlay = new FrameLayout(this);
        overlay.setBackgroundColor(Color.parseColor("#060910"));
        overlay.setClickable(true);
        overlay.setFocusable(true);

        LinearLayout card = new LinearLayout(this);
        card.setOrientation(LinearLayout.VERTICAL);
        card.setGravity(Gravity.CENTER_HORIZONTAL);
        card.setPadding(dp(24), dp(24), dp(24), dp(24));
        GradientDrawable cardBg = new GradientDrawable();
        cardBg.setColor(Color.parseColor("#0b1220"));
        cardBg.setCornerRadius(dp(20));
        cardBg.setStroke(dp(1), Color.parseColor("#1e293b"));
        card.setBackground(cardBg);

        TextView title = new TextView(this);
        title.setText("gx v" + APP_VERSION);
        title.setTextSize(24f);
        title.setTypeface(Typeface.DEFAULT_BOLD);
        title.setTextColor(Color.parseColor("#2dd4bf"));
        title.setGravity(Gravity.CENTER);
        card.addView(title);

        splashStatusView = new TextView(this);
        splashStatusView.setText("Starting standalone local engine (:8780)...");
        splashStatusView.setTextSize(14f);
        splashStatusView.setTextColor(Color.parseColor("#94a3b8"));
        splashStatusView.setGravity(Gravity.CENTER);
        LinearLayout.LayoutParams statusLp = new LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT,
            ViewGroup.LayoutParams.WRAP_CONTENT
        );
        statusLp.topMargin = dp(10);
        card.addView(splashStatusView, statusLp);

        ScrollView diagScroll = new ScrollView(this);
        splashDiagView = new TextView(this);
        splashDiagView.setTextSize(11f);
        splashDiagView.setTypeface(Typeface.MONOSPACE);
        splashDiagView.setTextColor(Color.parseColor("#cbd5e1"));
        splashDiagView.setBackgroundColor(Color.parseColor("#020617"));
        splashDiagView.setPadding(dp(12), dp(12), dp(12), dp(12));
        splashDiagView.setVisibility(View.GONE);
        diagScroll.addView(splashDiagView);
        LinearLayout.LayoutParams diagLp = new LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT,
            dp(180)
        );
        diagLp.topMargin = dp(12);
        diagScroll.setVisibility(View.GONE);
        card.addView(diagScroll, diagLp);

        splashActionRow = new LinearLayout(this);
        splashActionRow.setOrientation(LinearLayout.HORIZONTAL);
        splashActionRow.setGravity(Gravity.CENTER);
        splashActionRow.setVisibility(View.GONE);

        Button retryBtn = new Button(this);
        retryBtn.setText("Retry Engine");
        retryBtn.setTextColor(Color.parseColor("#020617"));
        retryBtn.setBackgroundColor(Color.parseColor("#2dd4bf"));
        retryBtn.setPadding(dp(16), dp(8), dp(16), dp(8));
        retryBtn.setOnClickListener(v -> {
            showSplashOverlay("Restarting local engine (:8780)...", null);
            startDaemonAction(GxDaemonService.ACTION_RESTART);
            waitForGatewayAndLoad("http://127.0.0.1:8780" + defaultRoute);
        });
        splashActionRow.addView(retryBtn);

        Button permBtn = new Button(this);
        permBtn.setText("Grant Storage Access");
        permBtn.setTextColor(Color.parseColor("#f8fafc"));
        permBtn.setBackgroundColor(Color.parseColor("#1e293b"));
        permBtn.setPadding(dp(16), dp(8), dp(16), dp(8));
        LinearLayout.LayoutParams permLp = new LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.WRAP_CONTENT,
            ViewGroup.LayoutParams.WRAP_CONTENT
        );
        permLp.leftMargin = dp(10);
        permBtn.setOnClickListener(v -> {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                try {
                    Intent intent = new Intent(Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION);
                    intent.setData(Uri.parse("package:" + getPackageName()));
                    startActivity(intent);
                } catch (Exception ignored) {
                }
            }
        });
        splashActionRow.addView(permBtn, permLp);

        LinearLayout.LayoutParams rowLp = new LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT,
            ViewGroup.LayoutParams.WRAP_CONTENT
        );
        rowLp.topMargin = dp(14);
        card.addView(splashActionRow, rowLp);

        FrameLayout.LayoutParams cardLp = new FrameLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT,
            ViewGroup.LayoutParams.WRAP_CONTENT,
            Gravity.CENTER
        );
        cardLp.leftMargin = dp(20);
        cardLp.rightMargin = dp(20);
        overlay.addView(card, cardLp);
        return overlay;
    }

    private void showSplashOverlay(String statusText, String diagLog) {
        runOnUiThread(() -> {
            if (splashOverlay == null) return;
            splashOverlay.setVisibility(View.VISIBLE);
            if (splashStatusView != null) {
                splashStatusView.setText(statusText != null ? statusText : "Starting local engine...");
            }
            if (splashDiagView != null) {
                View diagParent = (View) splashDiagView.getParent();
                if (diagLog != null && !diagLog.isEmpty()) {
                    splashDiagView.setText(diagLog);
                    splashDiagView.setVisibility(View.VISIBLE);
                    if (diagParent != null) diagParent.setVisibility(View.VISIBLE);
                    if (splashActionRow != null) splashActionRow.setVisibility(View.VISIBLE);
                } else {
                    splashDiagView.setVisibility(View.GONE);
                    if (diagParent != null) diagParent.setVisibility(View.GONE);
                    if (splashActionRow != null) splashActionRow.setVisibility(View.GONE);
                }
            }
        });
    }

    private void hideSplashOverlay() {
        runOnUiThread(() -> {
            if (splashOverlay != null) {
                splashOverlay.setVisibility(View.GONE);
            }
        });
    }

    @SuppressLint("SetJavaScriptEnabled")
    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        isQuestDevice = detectQuestHardware();
        hadAllFilesPermission = GxDaemonService.hasAllFilesPermission();
        defaultRoute = isQuestDevice ? "/quest" : "/deck";

        Window win = getWindow();
        if (win != null) {
            win.setStatusBarColor(Color.parseColor("#060910"));
            win.setNavigationBarColor(Color.parseColor("#060910"));
        }

        // Root container absorbs system bar + cutout + IME insets cleanly on Android 15/16
        FrameLayout root = new FrameLayout(this);
        root.setBackgroundColor(Color.parseColor("#060910"));
        root.setFitsSystemWindows(false);
        root.setOnApplyWindowInsetsListener((View v, WindowInsets insets) -> {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                Insets bars = insets.getInsets(
                    WindowInsets.Type.systemBars()
                        | WindowInsets.Type.displayCutout()
                        | WindowInsets.Type.ime()
                );
                v.setPadding(bars.left, bars.top, bars.right, bars.bottom);
                return WindowInsets.CONSUMED;
            } else {
                v.setPadding(
                    insets.getSystemWindowInsetLeft(),
                    insets.getSystemWindowInsetTop(),
                    insets.getSystemWindowInsetRight(),
                    insets.getSystemWindowInsetBottom()
                );
                return insets.consumeSystemWindowInsets();
            }
        });

        webView = new WebView(this);
        // Hardware compositing & stable dark background prevent Android WebView black-screen flickering
        webView.setLayerType(View.LAYER_TYPE_HARDWARE, null);
        webView.setBackgroundColor(Color.parseColor("#060910"));
        webView.setVerticalScrollBarEnabled(true);
        webView.setHorizontalScrollBarEnabled(false);
        webView.setOverScrollMode(View.OVER_SCROLL_NEVER);
        WebSettings settings = webView.getSettings();
        settings.setJavaScriptEnabled(true);
        settings.setDomStorageEnabled(true);
        settings.setDatabaseEnabled(true);
        settings.setAllowFileAccess(false);
        settings.setLoadWithOverviewMode(true);
        settings.setUseWideViewPort(true);
        settings.setTextZoom(100);

        webView.setWebViewClient(new WebViewClient() {
            @Override
            public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest request) {
                Uri uri = request != null ? request.getUrl() : null;
                return maybeOpenExternally(uri);
            }

            @Override
            @SuppressWarnings("deprecation")
            public boolean shouldOverrideUrlLoading(WebView view, String url) {
                return maybeOpenExternally(url != null ? Uri.parse(url) : null);
            }

            @Override
            public void onPageFinished(WebView view, String url) {
                super.onPageFinished(view, url);
                if (url != null && url.startsWith("http://127.0.0.1:8780")) {
                    if (!initialGatewayLoaded) {
                        initialGatewayLoaded = true;
                        view.clearHistory();
                    }
                    hideSplashOverlay();
                }
            }

            @Override
            public void onReceivedError(WebView view, android.webkit.WebResourceRequest request, android.webkit.WebResourceError error) {
                if (request != null && request.isForMainFrame()
                    && error != null && error.getErrorCode() == WebViewClient.ERROR_CONNECT) {
                    Uri reqUri = request.getUrl();
                    if (reqUri != null && "127.0.0.1".equals(reqUri.getHost())) {
                        initialGatewayLoaded = false;
                        showSplashOverlay("Reconnecting local engine (:8780)...", null);
                        startDaemonAction(GxDaemonService.ACTION_START_DAEMON);
                        waitForGatewayAndLoad("http://127.0.0.1:8780" + defaultRoute);
                        return;
                    }
                }
                super.onReceivedError(view, request, error);
            }

            @Override
            public boolean onRenderProcessGone(WebView view, RenderProcessGoneDetail detail) {
                initialGatewayLoaded = false;
                showSplashOverlay("Restoring GxMesh view...", null);
                startDaemonAction(GxDaemonService.ACTION_START_DAEMON);
                waitForGatewayAndLoad("http://127.0.0.1:8780" + defaultRoute);
                return true;
            }
        });

        webView.setWebChromeClient(new WebChromeClient() {
            @Override
            public boolean onShowFileChooser(
                WebView vw,
                ValueCallback<Uri[]> callback,
                FileChooserParams params
            ) {
                if (filePathCallback != null) {
                    filePathCallback.onReceiveValue(null);
                }
                filePathCallback = callback;
                try {
                    Intent chooser = params != null
                        ? params.createIntent()
                        : new Intent(Intent.ACTION_GET_CONTENT).setType("*/*");
                    chooser.addCategory(Intent.CATEGORY_OPENABLE);
                    startActivityForResult(chooser, FILE_CHOOSER_REQUEST_CODE);
                    return true;
                } catch (Throwable t) {
                    try {
                        Intent fallback = new Intent(Intent.ACTION_GET_CONTENT);
                        fallback.addCategory(Intent.CATEGORY_OPENABLE);
                        fallback.setType("*/*");
                        startActivityForResult(
                            Intent.createChooser(fallback, "Choose file"),
                            FILE_CHOOSER_REQUEST_CODE
                        );
                        return true;
                    } catch (Throwable t2) {
                        filePathCallback = null;
                        return false;
                    }
                }
            }
        });

        webView.addJavascriptInterface(new GxJsBridge(), "GxAndroid");

        root.addView(webView, new FrameLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT,
            ViewGroup.LayoutParams.MATCH_PARENT
        ));

        splashOverlay = buildNativeSplashOverlay();
        root.addView(splashOverlay, new FrameLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT,
            ViewGroup.LayoutParams.MATCH_PARENT
        ));

        setContentView(root);
        root.requestApplyInsets();

        showSplashOverlay("Starting standalone local engine (:8780)...", null);
        startDaemonAction(GxDaemonService.ACTION_START_DAEMON);
        handleOAuthRedirectIntent(getIntent());
        waitForGatewayAndLoad("http://127.0.0.1:8780" + defaultRoute);
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        setIntent(intent);
        handleOAuthRedirectIntent(intent);
    }

    private void handleOAuthRedirectIntent(Intent intent) {
        if (intent == null || !Intent.ACTION_VIEW.equals(intent.getAction())) return;
        Uri data = intent.getData();
        if (data == null) return;
        String scheme = data.getScheme();
        if (scheme == null) return;
        boolean isOAuthRedirect = scheme.startsWith("com.googleusercontent.apps.")
            || "gxmesh".equalsIgnoreCase(scheme);
        if (!isOAuthRedirect) return;

        final String code = data.getQueryParameter("code");
        final String state = data.getQueryParameter("state");
        final String err = data.getQueryParameter("error");
        if ((code == null || code.isEmpty()) && (err == null || err.isEmpty())) {
            return;
        }

        // Hand off the PKCE authorization code to the in-process Rust gateway on a background thread
        Thread t = new Thread(() -> {
            if (code != null && !code.isEmpty()) {
                try {
                    java.net.URL url = new java.net.URL("http://127.0.0.1:8780/api/gdrive/oauth/exchange-pkce");
                    java.net.HttpURLConnection conn = (java.net.HttpURLConnection) url.openConnection();
                    conn.setRequestMethod("POST");
                    conn.setRequestProperty("Content-Type", "application/json");
                    conn.setConnectTimeout(4000);
                    conn.setReadTimeout(12000);
                    conn.setDoOutput(true);
                    String body = "{\"code\":" + jsonQuote(code)
                        + ",\"state\":" + (state != null ? jsonQuote(state) : "null")
                        + "}";
                    try (java.io.OutputStream os = conn.getOutputStream()) {
                        os.write(body.getBytes(java.nio.charset.StandardCharsets.UTF_8));
                    }
                    conn.getResponseCode();
                    conn.disconnect();
                } catch (Throwable ignored) {
                }
            }
            runOnUiThread(() -> {
                if (webView != null) {
                    webView.evaluateJavascript(
                        "(function(){ if (window.gxOnAppResume) window.gxOnAppResume(); })()",
                        null
                    );
                }
            });
        }, "gx-pkce-exchange");
        t.setDaemon(true);
        t.start();
    }

    private static String jsonQuote(String s) {
        if (s == null) return "null";
        StringBuilder sb = new StringBuilder("\"");
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            if (c == '\\' || c == '"') sb.append('\\');
            sb.append(c);
        }
        sb.append('"');
        return sb.toString();
    }

    private boolean maybeOpenExternally(Uri uri) {
        if (uri == null) return false;
        String host = uri.getHost();
        if ("127.0.0.1".equals(host) || "localhost".equalsIgnoreCase(host)) {
            return false;
        }
        String scheme = uri.getScheme();
        if ("http".equalsIgnoreCase(scheme) || "https".equalsIgnoreCase(scheme)) {
            openInSystemBrowser(uri.toString());
            return true;
        }
        return false;
    }

    /**
     * Opens OAuth and external URLs in a native Chrome Custom Tab (AppAuth/RFC 8252 pattern)
     * with dark toolbar styling, falling back cleanly to the default system browser on Quest
     * or devices without Chrome. Never opens Google OAuth inside WebView.
     */
    private boolean openInSystemBrowser(String url) {
        if (url == null || url.trim().isEmpty()) return false;
        try {
            Intent intent = new Intent(Intent.ACTION_VIEW, Uri.parse(url));
            Bundle customTabsExtras = new Bundle();
            customTabsExtras.putBinder("android.support.customtabs.extra.SESSION", null);
            intent.putExtras(customTabsExtras);
            intent.putExtra("android.support.customtabs.extra.TOOLBAR_COLOR", Color.parseColor("#060910"));
            intent.putExtra("android.support.customtabs.extra.TITLE_VISIBILITY", 1);
            intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
            startActivity(intent);
            return true;
        } catch (Throwable ignored) {
            try {
                Intent plain = new Intent(Intent.ACTION_VIEW, Uri.parse(url));
                plain.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
                startActivity(plain);
                return true;
            } catch (Throwable ignored2) {
                return false;
            }
        }
    }

    @Override
    protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        super.onActivityResult(requestCode, resultCode, data);
        if (requestCode == FILE_CHOOSER_REQUEST_CODE) {
            if (filePathCallback != null) {
                Uri[] results = null;
                if (resultCode == Activity.RESULT_OK && data != null) {
                    Uri single = data.getData();
                    if (single != null) {
                        results = new Uri[]{single};
                    } else if (data.getClipData() != null && data.getClipData().getItemCount() > 0) {
                        ClipData clip = data.getClipData();
                        results = new Uri[clip.getItemCount()];
                        for (int i = 0; i < clip.getItemCount(); i++) {
                            results[i] = clip.getItemAt(i).getUri();
                        }
                    }
                }
                filePathCallback.onReceiveValue(results);
                filePathCallback = null;
            }
        }
    }

    private boolean isGatewayHealthy() {
        try {
            java.net.HttpURLConnection conn =
                (java.net.HttpURLConnection) new java.net.URL("http://127.0.0.1:8780/health").openConnection();
            conn.setConnectTimeout(300);
            conn.setReadTimeout(300);
            int code = conn.getResponseCode();
            conn.disconnect();
            return code == 200;
        } catch (Exception ignored) {
            return false;
        }
    }

    @Override
    protected void onResume() {
        super.onResume();
        boolean nowGranted = GxDaemonService.hasAllFilesPermission();
        if (!hadAllFilesPermission && nowGranted) {
            hadAllFilesPermission = true;
            initialGatewayLoaded = false;
            showSplashOverlay("All-Files Storage enabled — switching vault to /GxMesh/...", null);
            startDaemonAction(GxDaemonService.ACTION_RESTART);
            waitForGatewayAndLoad("http://127.0.0.1:8780" + defaultRoute);
            return;
        }
        // Keep local daemon alive and verify WebView is not stuck blank on resume
        startDaemonAction(GxDaemonService.ACTION_START_DAEMON);
        if (!initialGatewayLoaded) {
            showSplashOverlay("Starting local engine (:8780)...", null);
            waitForGatewayAndLoad("http://127.0.0.1:8780" + defaultRoute);
            return;
        }
        final String curUrl = webView != null ? webView.getUrl() : null;
        final boolean needsUrlReload = curUrl == null
            || curUrl.isEmpty()
            || "about:blank".equalsIgnoreCase(curUrl)
            || !curUrl.startsWith("http://127.0.0.1:8780");

        Thread probe = new Thread(() -> {
            boolean healthy = isGatewayHealthy();
            if (!healthy) {
                initialGatewayLoaded = false;
                showSplashOverlay("Reconnecting local engine (:8780)...", null);
                startDaemonAction(GxDaemonService.ACTION_START_DAEMON);
                waitForGatewayAndLoad("http://127.0.0.1:8780" + defaultRoute);
                return;
            }
            if (needsUrlReload) {
                initialGatewayLoaded = false;
                runOnUiThread(() -> {
                    if (webView != null) {
                        webView.loadUrl("http://127.0.0.1:8780" + defaultRoute);
                    }
                });
                return;
            }
            runOnUiThread(() -> {
                if (webView != null) {
                    webView.postDelayed(() -> {
                        if (webView != null) {
                            webView.evaluateJavascript(
                                "(function(){ if (window.gxOnAppResume) window.gxOnAppResume(); return Boolean(document.getElementById('root') && document.getElementById('root').childElementCount > 0); })()",
                                val -> {
                                    if ("false".equals(val)) {
                                        initialGatewayLoaded = false;
                                        webView.loadUrl("http://127.0.0.1:8780" + defaultRoute);
                                    }
                                }
                            );
                        }
                    }, 250L);
                }
            });
        }, "gx-resume-health");
        probe.setDaemon(true);
        probe.start();
    }

    private void startDaemonAction(String action) {
        Intent svc = new Intent(this, GxDaemonService.class);
        svc.setAction(action);
        try {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                startForegroundService(svc);
            } else {
                startService(svc);
            }
        } catch (Throwable ignored) {
            try {
                startService(svc);
            } catch (Throwable ignored2) {
            }
        }
    }

    private void waitForGatewayAndLoad(String targetUrl) {
        if (healthPollRunning || isFinishing() || isDestroyed() || healthExecutor.isShutdown()) {
            return;
        }
        healthPollRunning = true;
        healthExecutor.execute(() -> {
            try {
                boolean ready = false;
                for (int i = 0; i < 70; i++) {
                    if (isGatewayHealthy()) {
                        ready = true;
                        break;
                    }
                    try {
                        Thread.sleep(200L);
                    } catch (InterruptedException e) {
                        break;
                    }
                }
                if (ready) {
                    runOnUiThread(() -> {
                        if (webView != null) {
                            webView.loadUrl(targetUrl);
                        }
                    });
                } else {
                    File jniLib = new File(getApplicationInfo().nativeLibraryDir, "libgxmesh.so");
                    File recv = GxDaemonService.resolveWritableRecvDir(this);
                    String diag = "jniLib=" + jniLib.getAbsolutePath()
                        + " (exists=" + jniLib.exists() + ", loaded=" + GxNativeBridge.isLibraryLoaded()
                        + ", running=" + (GxNativeBridge.isLibraryLoaded() && GxNativeBridge.isRunning()) + ")\n"
                        + (GxNativeBridge.getLoadError() != null ? "loadError=" + GxNativeBridge.getLoadError() + "\n" : "")
                        + "allFilesPermission=" + GxDaemonService.hasAllFilesPermission() + "\n"
                        + "recvDir=" + recv.getAbsolutePath() + "\n"
                        + "--- daemon.log ---\n"
                        + GxDaemonService.readLogTail(this, 35);
                    showSplashOverlay("Local engine (:8780) did not respond yet. Tap Retry or view logs below:", diag);
                }
            } finally {
                healthPollRunning = false;
            }
        });
    }

    @Override
    protected void onDestroy() {
        healthExecutor.shutdownNow();
        super.onDestroy();
    }

    @Override
    public void onBackPressed() {
        if (webView != null) {
            webView.evaluateJavascript(
                "(function(){ return window.gxHandleBack ? window.gxHandleBack() : false; })()",
                value -> {
                    if (!"true".equals(value)) {
                        // Never navigate back into a blank/non-gateway history entry; minimize cleanly
                        finish();
                    }
                }
            );
        } else {
            super.onBackPressed();
        }
    }

    public final class GxJsBridge {
        @JavascriptInterface
        public String getVersionName() {
            return APP_VERSION;
        }

        @JavascriptInterface
        public long getAvailableRamBytes() {
            android.app.ActivityManager am = (android.app.ActivityManager) getSystemService(Context.ACTIVITY_SERVICE);
            if (am == null) {
                return -1L;
            }
            android.app.ActivityManager.MemoryInfo info = new android.app.ActivityManager.MemoryInfo();
            am.getMemoryInfo(info);
            return info.availMem;
        }

        @JavascriptInterface
        public boolean isQuest() {
            return isQuestDevice;
        }

        @JavascriptInterface
        public boolean hasAllFilesPermission() {
            return GxDaemonService.hasAllFilesPermission();
        }

        @JavascriptInterface
        public boolean hasStoragePermission() {
            return GxDaemonService.hasAllFilesPermission();
        }

        @JavascriptInterface
        public void requestStoragePermission() {
            runOnUiThread(() -> {
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                    try {
                        Intent intent = new Intent(Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION);
                        intent.setData(Uri.parse("package:" + getPackageName()));
                        startActivity(intent);
                    } catch (Exception e) {
                        try {
                            Intent fallback = new Intent(Settings.ACTION_MANAGE_ALL_FILES_ACCESS_PERMISSION);
                            startActivity(fallback);
                        } catch (Exception ignored) {
                        }
                    }
                }
            });
        }

        @JavascriptInterface
        public boolean canInstallPackages() {
            return Build.VERSION.SDK_INT < Build.VERSION_CODES.O || getPackageManager().canRequestPackageInstalls();
        }

        @JavascriptInterface
        public void requestInstallPermission() {
            runOnUiThread(() -> {
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                    try {
                        Intent intent = new Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES);
                        intent.setData(Uri.parse("package:" + getPackageName()));
                        startActivity(intent);
                    } catch (Exception ignored) {
                    }
                }
            });
        }

        @JavascriptInterface
        public String installApk(String path) {
            return GxPackageInstaller.installApk(MainActivity.this, path);
        }

        @JavascriptInterface
        public void uninstallPackage(String packageName) {
            runOnUiThread(() -> GxPackageInstaller.uninstallPackage(MainActivity.this, packageName));
        }

        @JavascriptInterface
        public boolean isPackageInstalled(String packageName) {
            if (packageName == null || packageName.isEmpty()) {
                return false;
            }
            try {
                getPackageManager().getPackageInfo(packageName, 0);
                return true;
            } catch (PackageManager.NameNotFoundException e) {
                return false;
            }
        }

        @JavascriptInterface
        public long getInstalledPackageVersionCode(String packageName) {
            if (packageName == null || packageName.isEmpty()) {
                return -1L;
            }
            try {
                PackageInfo info = getPackageManager().getPackageInfo(packageName, 0);
                return Build.VERSION.SDK_INT >= Build.VERSION_CODES.P
                    ? info.getLongVersionCode()
                    : info.versionCode;
            } catch (PackageManager.NameNotFoundException e) {
                return -1L;
            }
        }

        @JavascriptInterface
        public boolean openAppPackage(String packageName) {
            if (packageName == null || packageName.isEmpty()) {
                return false;
            }
            Intent launch = getPackageManager().getLaunchIntentForPackage(packageName);
            if (launch == null) {
                return false;
            }
            launch.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
            runOnUiThread(() -> {
                try {
                    startActivity(launch);
                } catch (Throwable ignored) {
                }
            });
            return true;
        }

        @JavascriptInterface
        public void copyText(String text) {
            runOnUiThread(() -> {
                ClipboardManager cm = (ClipboardManager) getSystemService(Context.CLIPBOARD_SERVICE);
                if (cm != null) {
                    cm.setPrimaryClip(ClipData.newPlainText("gx", text != null ? text : ""));
                }
            });
        }

        @JavascriptInterface
        public boolean openExternalUrl(String url) {
            if (url == null || url.trim().isEmpty()) {
                return false;
            }
            return openInSystemBrowser(url);
        }

        @JavascriptInterface
        public void notifyJobProgress(String title, String detail, int percent) {
            runOnUiThread(() -> {
                Intent svc = new Intent(MainActivity.this, GxDaemonService.class);
                svc.setAction(GxDaemonService.ACTION_JOB_PROGRESS);
                svc.putExtra(GxDaemonService.EXTRA_TITLE, title != null ? title : "gx Download");
                svc.putExtra(GxDaemonService.EXTRA_DETAIL, detail != null ? detail : "Transferring...");
                svc.putExtra(GxDaemonService.EXTRA_PERCENT, percent);
                try {
                    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                        startForegroundService(svc);
                    } else {
                        startService(svc);
                    }
                } catch (Throwable ignored) {
                }
            });
        }

        @JavascriptInterface
        public void notifyJobsIdle() {
            runOnUiThread(() -> startDaemonAction(GxDaemonService.ACTION_ALL_IDLE));
        }

        @JavascriptInterface
        public void startVirtualLan(String localIp) {
            // Standalone v0.9.8 operates directly over local Wi-Fi & Google Drive without a VPN service.
        }

        @JavascriptInterface
        public void stopVirtualLan() {
            // No-op: VPN service removed from Release APK manifest to keep permissions minimal.
        }

        @JavascriptInterface
        public void switchMode(String route) {
            final String target = (route != null && route.startsWith("/")) ? route : "/deck";
            runOnUiThread(() -> webView.loadUrl("http://127.0.0.1:8780" + target));
        }

        @JavascriptInterface
        public void restartDaemon() {
            runOnUiThread(() -> {
                initialGatewayLoaded = false;
                showSplashOverlay("Restarting local engine (:8780)...", null);
                startDaemonAction(GxDaemonService.ACTION_RESTART);
                waitForGatewayAndLoad("http://127.0.0.1:8780" + defaultRoute);
            });
        }
    }
}
