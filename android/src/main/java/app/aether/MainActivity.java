package app.aether;

import android.app.NativeActivity;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.ContentValues;
import android.content.Context;
import android.content.Intent;
import android.database.Cursor;
import android.net.Uri;
import android.os.Bundle;
import android.os.Environment;
import android.provider.MediaStore;
import android.provider.OpenableColumns;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import java.io.File;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.StandardCopyOption;

public class MainActivity extends NativeActivity {
    private static final long POLL_MILLIS = 150;
    private static final int PICK_REQUEST = 4242;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        watchFiles();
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

    @Override
    protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        super.onActivityResult(requestCode, resultCode, data);
        if (requestCode != PICK_REQUEST || resultCode != RESULT_OK || data == null || data.getData() == null) {
            return;
        }
        final Uri uri = data.getData();
        new Thread(() -> {
            try {
                String name = "import.bin";
                try (Cursor cursor = getContentResolver().query(uri, null, null, null, null)) {
                    if (cursor != null && cursor.moveToFirst()) {
                        int column = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME);
                        if (column >= 0) {
                            name = cursor.getString(column);
                        }
                    }
                }
                name = name.replaceAll("[^A-Za-z0-9._-]", "_");
                File inbox = new File(getFilesDir(), "inbox");
                inbox.mkdirs();
                File temp = new File(inbox, name + ".tmp");
                try (InputStream input = getContentResolver().openInputStream(uri)) {
                    Files.copy(input, temp.toPath(), StandardCopyOption.REPLACE_EXISTING);
                }
                Files.move(temp.toPath(), new File(inbox, name).toPath(), StandardCopyOption.REPLACE_EXISTING);
            } catch (Exception ignored) {
            }
        }).start();
    }

    private void watchFiles() {
        final File files = getFilesDir();
        final File clipboard = new File(files, "clipboard.txt");
        final File outbox = new File(files, "outbox");
        final File pick = new File(files, "import_request.txt");
        Thread watcher = new Thread(() -> {
            while (true) {
                try {
                    if (clipboard.exists()) {
                        final String text = new String(Files.readAllBytes(clipboard.toPath()), StandardCharsets.UTF_8);
                        runOnUiThread(() -> {
                            ClipboardManager manager = (ClipboardManager) getSystemService(Context.CLIPBOARD_SERVICE);
                            manager.setPrimaryClip(ClipData.newPlainText("Aether AI link", text));
                            clipboard.delete();
                        });
                    }
                    File[] pending = outbox.listFiles();
                    if (pending != null) {
                        for (File file : pending) {
                            if (!file.getName().endsWith(".tmp")) {
                                saveToDownloads(file);
                            }
                        }
                    }
                    if (pick.exists()) {
                        pick.delete();
                        runOnUiThread(() -> {
                            Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT);
                            intent.addCategory(Intent.CATEGORY_OPENABLE);
                            intent.setType("*/*");
                            startActivityForResult(intent, PICK_REQUEST);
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

    private void saveToDownloads(File file) {
        try {
            ContentValues values = new ContentValues();
            values.put(MediaStore.MediaColumns.DISPLAY_NAME, file.getName());
            values.put(MediaStore.MediaColumns.MIME_TYPE, "application/octet-stream");
            values.put(MediaStore.MediaColumns.RELATIVE_PATH, Environment.DIRECTORY_DOWNLOADS + "/Aether");
            Uri target = getContentResolver().insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values);
            if (target == null) {
                return;
            }
            try (OutputStream output = getContentResolver().openOutputStream(target)) {
                Files.copy(file.toPath(), output);
            }
            file.delete();
        } catch (Exception ignored) {
        }
    }
}
