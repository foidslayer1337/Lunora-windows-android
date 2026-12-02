package pl.bigp.player;

import android.annotation.SuppressLint;
import android.app.Activity;
import android.content.Context;
import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;
import android.webkit.JavascriptInterface;
import android.webkit.PermissionRequest;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceRequest;
import android.webkit.WebResourceResponse;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.Toast;

import androidx.webkit.WebViewAssetLoader;

import org.json.JSONObject;

import java.io.ByteArrayOutputStream;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.net.URLEncoder;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.security.SecureRandom;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

public class MainActivity extends Activity {
    private static final String CLIENT_ID = "b15c32c4e2004022ab11b0e5bff983b7";
    private static final String REDIRECT_URI = "bigpplayer://callback";
    private static final String ASSET_ORIGIN = "https://appassets.androidplatform.net";

    private final ExecutorService executor = Executors.newSingleThreadExecutor();
    private WebView webView;
    private WebViewAssetLoader assetLoader;
    private String codeVerifier;
    private String expectedState;
    private boolean pageLoaded;
    private boolean pendingAuthCallback;

    @SuppressLint({"SetJavaScriptEnabled", "JavascriptInterface"})
    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        getWindow().setStatusBarColor(android.graphics.Color.rgb(13, 16, 14));
        getWindow().setNavigationBarColor(android.graphics.Color.rgb(13, 16, 14));

        codeVerifier = prefs().getString("pending_verifier", null);
        expectedState = prefs().getString("pending_state", null);

        assetLoader = new WebViewAssetLoader.Builder()
                .addPathHandler("/assets/", new WebViewAssetLoader.AssetsPathHandler(this))
                .build();

        webView = new WebView(this);
        WebSettings settings = webView.getSettings();
        settings.setJavaScriptEnabled(true);
        settings.setDomStorageEnabled(true);
        settings.setMediaPlaybackRequiresUserGesture(false);
        settings.setAllowFileAccess(false);
        settings.setAllowContentAccess(false);
        webView.addJavascriptInterface(new PlayerBridge(), "AndroidBridge");
        webView.setWebViewClient(new WebViewClient() {
            @Override
            public WebResourceResponse shouldInterceptRequest(WebView view, WebResourceRequest request) {
                return assetLoader.shouldInterceptRequest(request.getUrl());
            }

            @Override
            public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest request) {
                Uri target = request.getUrl();
                String origin = target.getScheme() + "://" + target.getHost();
                if (ASSET_ORIGIN.equals(origin)) return false;
                if ("http".equals(target.getScheme()) || "https".equals(target.getScheme())) {
                    startActivity(new Intent(Intent.ACTION_VIEW, target));
                    return true;
                }
                return true;
            }

            @Override
            public void onPageFinished(WebView view, String url) {
                super.onPageFinished(view, url);
                if (url.startsWith(ASSET_ORIGIN)) {
                    pageLoaded = true;
                    if (pendingAuthCallback) notifyWebAuthComplete();
                }
            }
        });
        webView.setWebChromeClient(new WebChromeClient() {
            @Override
            public void onPermissionRequest(PermissionRequest request) {
                runOnUiThread(() -> {
                    boolean trustedOrigin = request.getOrigin() != null
                            && ASSET_ORIGIN.equals(request.getOrigin().toString());
                    String[] resources = request.getResources();
                    if (trustedOrigin && resources.length == 1
                            && PermissionRequest.RESOURCE_PROTECTED_MEDIA_ID.equals(resources[0])) {
                        request.grant(resources);
                    } else {
                        request.deny();
                    }
                });
            }
        });

        setContentView(webView);
        webView.loadUrl(ASSET_ORIGIN + "/assets/index.html");
        handleAuthIntent(getIntent());
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        setIntent(intent);
        handleAuthIntent(intent);
    }

    private void startLogin() {
        try {
            codeVerifier = randomUrlSafe(64);
            expectedState = randomUrlSafe(24);
            prefs().edit()
                    .putString("pending_verifier", codeVerifier)
                    .putString("pending_state", expectedState)
                    .apply();
            String challenge = base64Url(MessageDigest.getInstance("SHA-256")
                    .digest(codeVerifier.getBytes(StandardCharsets.US_ASCII)));
            Uri authUri = Uri.parse("https://accounts.spotify.com/authorize")
                    .buildUpon()
                    .appendQueryParameter("client_id", CLIENT_ID)
                    .appendQueryParameter("response_type", "code")
                    .appendQueryParameter("redirect_uri", REDIRECT_URI)
                    .appendQueryParameter("scope", "streaming user-read-playback-state user-modify-playback-state")
                    .appendQueryParameter("code_challenge_method", "S256")
                    .appendQueryParameter("code_challenge", challenge)
                    .appendQueryParameter("state", expectedState)
                    .build();
            startActivity(new Intent(Intent.ACTION_VIEW, authUri));
        } catch (Exception e) {
            showToast("Nie udało się rozpocząć logowania do Spotify.");
        }
    }

    private void handleAuthIntent(Intent intent) {
        Uri uri = intent == null ? null : intent.getData();
        if (uri == null || !"bigpplayer".equals(uri.getScheme())) return;
        String error = uri.getQueryParameter("error");
        if (error != null) {
            notifyWebError("Logowanie nie powiodło się: " + error);
            clearPendingAuth();
            return;
        }
        String returnedState = uri.getQueryParameter("state");
        String code = uri.getQueryParameter("code");
        if (code == null || expectedState == null || !expectedState.equals(returnedState) || codeVerifier == null) {
            notifyWebError("Odpowiedź logowania była nieprawidłowa. Spróbuj ponownie.");
            clearPendingAuth();
            return;
        }
        String verifier = codeVerifier;
        executor.execute(() -> {
            try {
                JSONObject token = postForm("https://accounts.spotify.com/api/token", form(
                        "client_id", CLIENT_ID,
                        "grant_type", "authorization_code",
                        "code", code,
                        "redirect_uri", REDIRECT_URI,
                        "code_verifier", verifier));
                saveToken(token, null);
                if (!prefs().getBoolean("streaming_scopes_requested", false)) {
                    notifyWebError("Spotify nie przyznal zgody na streaming. Zaloguj sie ponownie i zaakceptuj wymagane uprawnienia.");
                    return;
                }
                pendingAuthCallback = true;
                runOnUiThread(() -> {
                    if (pageLoaded) notifyWebAuthComplete();
                });
            } catch (Exception e) {
                notifyWebError("Nie udało się uzyskać tokenu Spotify: " + safeMessage(e));
            } finally {
                clearPendingAuth();
            }
        });
    }

    private void notifyWebAuthComplete() {
        if (webView == null || !pageLoaded) return;
        pendingAuthCallback = false;
        webView.evaluateJavascript("window.BigPPlayer && window.BigPPlayer.onTokenReceived()", null);
    }

    private void notifyWebError(String error) {
        runOnUiThread(() -> {
            if (webView == null || !pageLoaded) {
                showToast(error);
                return;
            }
            String json = JSONObject.quote(error);
            webView.evaluateJavascript("window.BigPPlayer && window.BigPPlayer.showError(" + json + ")", null);
        });
    }

    private void clearPendingAuth() {
        prefs().edit().remove("pending_verifier").remove("pending_state").apply();
        codeVerifier = null;
        expectedState = null;
    }

    private String getAccessToken() throws Exception {
        long expiry = prefs().getLong("expires_at", 0);
        String token = prefs().getString("access_token", null);
        if (token != null && System.currentTimeMillis() < expiry - 60_000) return token;
        String refresh = prefs().getString("refresh_token", null);
        if (refresh == null) return "";
        JSONObject refreshed = postForm("https://accounts.spotify.com/api/token", form(
                "client_id", CLIENT_ID,
                "grant_type", "refresh_token",
                "refresh_token", refresh));
        saveToken(refreshed, refresh);
        return refreshed.getString("access_token");
    }

    private void saveToken(JSONObject token, String oldRefreshToken) throws Exception {
        long expiresAt = System.currentTimeMillis() + token.optLong("expires_in", 3600) * 1000L;
        String refresh = token.optString("refresh_token", oldRefreshToken);
        android.content.SharedPreferences.Editor editor = prefs().edit()
                .putString("access_token", token.getString("access_token"))
                .putLong("expires_at", expiresAt);
        String scope = token.optString("scope", null);
        if (scope != null && !scope.isEmpty()) {
            java.util.List<String> granted = java.util.Arrays.asList(scope.split("\\s+"));
            editor.putBoolean("streaming_scopes_requested",
                    granted.contains("streaming") && granted.contains("user-modify-playback-state"));
        }
        if (refresh != null && !refresh.isEmpty()) editor.putString("refresh_token", refresh);
        editor.apply();
    }

    private JSONObject postForm(String url, String body) throws Exception {
        HttpURLConnection connection = (HttpURLConnection) new URL(url).openConnection();
        connection.setRequestMethod("POST");
        connection.setDoOutput(true);
        connection.setConnectTimeout(15000);
        connection.setReadTimeout(15000);
        connection.setRequestProperty("Content-Type", "application/x-www-form-urlencoded");
        try (OutputStream output = connection.getOutputStream()) {
            output.write(body.getBytes(StandardCharsets.UTF_8));
        }
        int code = connection.getResponseCode();
        InputStream input = code >= 400 ? connection.getErrorStream() : connection.getInputStream();
        ByteArrayOutputStream bytes = new ByteArrayOutputStream();
        byte[] buffer = new byte[4096];
        int count;
        while (input != null && (count = input.read(buffer)) != -1) bytes.write(buffer, 0, count);
        if (input != null) input.close();
        connection.disconnect();
        String response = new String(bytes.toByteArray(), StandardCharsets.UTF_8);
        if (code < 200 || code >= 300) {
            String detail = response;
            try { detail = new JSONObject(response).optString("error_description", response); }
            catch (Exception ignored) { }
            throw new Exception("HTTP " + code + ": " + detail);
        }
        return new JSONObject(response);
    }

    private String form(String... pairs) throws Exception {
        StringBuilder builder = new StringBuilder();
        for (int i = 0; i < pairs.length; i += 2) {
            if (builder.length() > 0) builder.append('&');
            builder.append(URLEncoder.encode(pairs[i], "UTF-8"));
            builder.append('=');
            builder.append(URLEncoder.encode(pairs[i + 1], "UTF-8"));
        }
        return builder.toString();
    }

    private String randomUrlSafe(int byteCount) {
        byte[] bytes = new byte[byteCount];
        new SecureRandom().nextBytes(bytes);
        return base64Url(bytes);
    }

    private String base64Url(byte[] bytes) {
        return android.util.Base64.encodeToString(bytes,
                android.util.Base64.URL_SAFE | android.util.Base64.NO_WRAP | android.util.Base64.NO_PADDING);
    }

    private android.content.SharedPreferences prefs() {
        return getSharedPreferences("spotify", MODE_PRIVATE);
    }

    private String safeMessage(Exception error) {
        return error.getMessage() == null ? "sprawdź połączenie i ustawienia Spotify Developer" : error.getMessage();
    }

    private void showToast(String message) {
        runOnUiThread(() -> Toast.makeText(this, message, Toast.LENGTH_LONG).show());
    }

    public class PlayerBridge {
        @JavascriptInterface
        public String getAccessToken() {
            try { return MainActivity.this.getAccessToken(); }
            catch (Exception e) { return ""; }
        }

        @JavascriptInterface
        public boolean hasRefreshToken() {
            return prefs().contains("refresh_token");
        }

        @JavascriptInterface
        public boolean hasStreamingScopes() {
            return prefs().getBoolean("streaming_scopes_requested", false);
        }

        @JavascriptInterface
        public void login() {
            runOnUiThread(MainActivity.this::startLogin);
        }
    }

    @Override
    protected void onResume() {
        super.onResume();
        if (webView != null) webView.onResume();
    }

    @Override
    protected void onPause() {
        if (webView != null) webView.onPause();
        super.onPause();
    }

    @Override
    public void onBackPressed() {
        if (webView != null && webView.canGoBack()) webView.goBack();
        else super.onBackPressed();
    }

    @Override
    protected void onDestroy() {
        if (webView != null) {
            webView.stopLoading();
            webView.removeJavascriptInterface("AndroidBridge");
            webView.destroy();
            webView = null;
        }
        executor.shutdown();
        super.onDestroy();
    }
}
