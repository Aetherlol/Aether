package app.aether;

import android.app.NativeActivity;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.os.Bundle;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import java.io.File;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;

public class MainActivity extends NativeActivity {
    private static final long POLL_MILLIS = 150;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        watchClipboard();
    }

    @Override
    public void onWindowFocusChanged(boolean hasFocus) {
        super.onWindowFocusChanged(hasFocus);
        if (hasFocus) {
            WindowInsetsController controller = getWindow().getInsetsController();
            controller.setSystemBarsBehavior(WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE);
            controller.hide(WindowInsets.Type.systemBars());
        }
    }

    private void watchClipboard() {
        final File request = new File(getFilesDir(), "clipboard.txt");
        Thread watcher = new Thread(() -> {
            while (true) {
                try {
                    if (request.exists()) {
                        final String text = new String(Files.readAllBytes(request.toPath()), StandardCharsets.UTF_8);
                        runOnUiThread(() -> {
                            ClipboardManager manager = (ClipboardManager) getSystemService(Context.CLIPBOARD_SERVICE);
                            manager.setPrimaryClip(ClipData.newPlainText("Aether AI link", text));
                            request.delete();
                        });
                    }
                    Thread.sleep(POLL_MILLIS);
                } catch (Exception ignored) {
                }
            }
        });
        watcher.setDaemon(true);
        watcher.start();
    }
}
