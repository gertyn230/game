package com.gertyn.pixelvillage;

import android.app.Activity;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.content.Intent;
import android.os.Build;
import android.os.Bundle;
import android.text.InputType;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.Surface;
import android.view.SurfaceHolder;
import android.view.SurfaceView;
import android.view.View;
import android.view.Window;
import android.view.WindowManager;
import android.view.inputmethod.BaseInputConnection;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import android.view.inputmethod.InputMethodManager;

import com.google.android.gms.auth.api.signin.GoogleSignIn;
import com.google.android.gms.auth.api.signin.GoogleSignInAccount;
import com.google.android.gms.auth.api.signin.GoogleSignInClient;
import com.google.android.gms.auth.api.signin.GoogleSignInOptions;
import com.google.android.gms.common.api.ApiException;
import com.google.android.gms.tasks.Task;

import quad_native.QuadNative;

public class MainActivity extends Activity implements SurfaceHolder.Callback {
    private static final int RC_GOOGLE_SIGN_IN = 9001;
    private QuadSurfaceView surfaceView;

    private class QuadSurfaceView extends SurfaceView {
        public QuadSurfaceView(Context context) {
            super(context);
            getHolder().addCallback(MainActivity.this);
            setFocusable(true);
            setFocusableInTouchMode(true);
        }

        @Override
        public boolean onTouchEvent(MotionEvent event) {
            int action = event.getActionMasked();
            int pointerIndex = event.getActionIndex();
            int pointerId = event.getPointerId(pointerIndex);

            switch (action) {
                case MotionEvent.ACTION_DOWN:
                case MotionEvent.ACTION_POINTER_DOWN:
                    QuadNative.surfaceOnTouch(pointerId, 2, event.getX(pointerIndex), event.getY(pointerIndex));
                    break;
                case MotionEvent.ACTION_UP:
                case MotionEvent.ACTION_POINTER_UP:
                    QuadNative.surfaceOnTouch(pointerId, 1, event.getX(pointerIndex), event.getY(pointerIndex));
                    break;
                case MotionEvent.ACTION_MOVE:
                    for (int i = 0; i < event.getPointerCount(); i++) {
                        QuadNative.surfaceOnTouch(event.getPointerId(i), 0, event.getX(i), event.getY(i));
                    }
                    break;
                case MotionEvent.ACTION_CANCEL:
                    for (int i = 0; i < event.getPointerCount(); i++) {
                        QuadNative.surfaceOnTouch(event.getPointerId(i), 3, event.getX(i), event.getY(i));
                    }
                    break;
            }
            return true;
        }

        @Override
        public InputConnection onCreateInputConnection(EditorInfo outAttrs) {
            outAttrs.inputType = InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD;
            outAttrs.imeOptions = EditorInfo.IME_FLAG_NO_EXTRACT_UI;
            return new BaseInputConnection(this, false) {
                @Override
                public boolean commitText(CharSequence text, int newCursorPosition) {
                    if (text != null) {
                        for (int i = 0; i < text.length(); i++) {
                            QuadNative.surfaceOnCharacter((int) text.charAt(i));
                        }
                    }
                    return true;
                }

                @Override
                public boolean deleteSurroundingText(int beforeLength, int afterLength) {
                    for (int i = 0; i < beforeLength; i++) {
                        QuadNative.surfaceOnKeyDown(KeyEvent.KEYCODE_DEL);
                        QuadNative.surfaceOnKeyUp(KeyEvent.KEYCODE_DEL);
                    }
                    return true;
                }
            };
        }
    }

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        requestWindowFeature(Window.FEATURE_NO_TITLE);
        getWindow().setFlags(WindowManager.LayoutParams.FLAG_FULLSCREEN, WindowManager.LayoutParams.FLAG_FULLSCREEN);

        surfaceView = new QuadSurfaceView(this);
        setContentView(surfaceView);
        QuadNative.activityOnCreate(this);
    }

    @Override
    protected void onResume() {
        super.onResume();
        QuadNative.activityOnResume();
    }

    @Override
    protected void onPause() {
        super.onPause();
        QuadNative.activityOnPause();
    }

    @Override
    protected void onDestroy() {
        super.onDestroy();
        QuadNative.activityOnDestroy();
    }

    @Override
    public void surfaceCreated(SurfaceHolder holder) {
        Surface surface = holder.getSurface();
        if (surface != null && surface.isValid()) {
            QuadNative.surfaceOnSurfaceCreated(surface);
        }
    }

    @Override
    public void surfaceChanged(SurfaceHolder holder, int format, int width, int height) {
        Surface surface = holder.getSurface();
        if (surface != null) {
            QuadNative.surfaceOnSurfaceChanged(surface, width, height);
        }
    }

    @Override
    public void surfaceDestroyed(SurfaceHolder holder) {
        QuadNative.surfaceOnSurfaceDestroyed(holder.getSurface());
    }

    @Override
    public boolean dispatchKeyEvent(KeyEvent event) {
        int keyCode = event.getKeyCode();
        if (event.getAction() == KeyEvent.ACTION_DOWN) {
            QuadNative.surfaceOnKeyDown(keyCode);
            int unicode = event.getUnicodeChar();
            if (unicode != 0) {
                QuadNative.surfaceOnCharacter(unicode);
            }
            if (keyCode == KeyEvent.KEYCODE_BACK) {
                return true;
            }
        } else if (event.getAction() == KeyEvent.ACTION_UP) {
            QuadNative.surfaceOnKeyUp(keyCode);
            if (keyCode == KeyEvent.KEYCODE_BACK) {
                return true;
            }
        } else if (event.getAction() == KeyEvent.ACTION_MULTIPLE && event.getCharacters() != null) {
            String chars = event.getCharacters();
            for (int i = 0; i < chars.length(); i++) {
                QuadNative.surfaceOnCharacter((int) chars.charAt(i));
            }
        }
        return super.dispatchKeyEvent(event);
    }

    public void showKeyboard(final boolean show) {
        runOnUiThread(new Runnable() {
            @Override
            public void run() {
                InputMethodManager imm = (InputMethodManager) getSystemService(Context.INPUT_METHOD_SERVICE);
                if (imm == null || surfaceView == null) return;
                if (show) {
                    surfaceView.requestFocus();
                    imm.showSoftInput(surfaceView, InputMethodManager.SHOW_IMPLICIT);
                } else {
                    imm.hideSoftInputFromWindow(surfaceView.getWindowToken(), 0);
                }
            }
        });
    }

    public void setFullScreen(final boolean fullscreen) {
        runOnUiThread(new Runnable() {
            @Override
            public void run() {
                View decor = getWindow().getDecorView();
                if (fullscreen) {
                    decor.setSystemUiVisibility(
                        View.SYSTEM_UI_FLAG_LAYOUT_STABLE
                        | View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION
                        | View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN
                        | View.SYSTEM_UI_FLAG_HIDE_NAVIGATION
                        | View.SYSTEM_UI_FLAG_FULLSCREEN
                        | View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY
                    );
                } else {
                    decor.setSystemUiVisibility(View.SYSTEM_UI_FLAG_VISIBLE);
                }
            }
        });
    }

    public String getClipboardText() {
        ClipboardManager cm = (ClipboardManager) getSystemService(Context.CLIPBOARD_SERVICE);
        if (cm != null && cm.hasPrimaryClip() && cm.getPrimaryClip() != null && cm.getPrimaryClip().getItemCount() > 0) {
            CharSequence text = cm.getPrimaryClip().getItemAt(0).coerceToText(this);
            return text != null ? text.toString() : null;
        }
        return null;
    }

    public void setClipboardText(final String text) {
        runOnUiThread(new Runnable() {
            @Override
            public void run() {
                ClipboardManager cm = (ClipboardManager) getSystemService(Context.CLIPBOARD_SERVICE);
                if (cm != null) {
                    cm.setPrimaryClip(ClipData.newPlainText("PixelVillage", text));
                }
            }
        });
    }

    public void startGoogleSignIn() {
        runOnUiThread(new Runnable() {
            @Override
            public void run() {
                String webClientId = BuildConfig.GOOGLE_WEB_CLIENT_ID;
                if (webClientId == null || webClientId.trim().isEmpty()) {
                    QuadNative.onGoogleSignInResult(null, "GOOGLE_WEB_CLIENT_ID is not configured");
                    return;
                }
                GoogleSignInOptions gso = new GoogleSignInOptions.Builder(GoogleSignInOptions.DEFAULT_SIGN_IN)
                    .requestIdToken(webClientId.trim())
                    .requestEmail()
                    .build();
                GoogleSignInClient client = GoogleSignIn.getClient(MainActivity.this, gso);
                startActivityForResult(client.getSignInIntent(), RC_GOOGLE_SIGN_IN);
            }
        });
    }

    @Override
    protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        super.onActivityResult(requestCode, resultCode, data);
        if (requestCode == RC_GOOGLE_SIGN_IN) {
            Task<GoogleSignInAccount> task = GoogleSignIn.getSignedInAccountFromIntent(data);
            try {
                GoogleSignInAccount account = task.getResult(ApiException.class);
                String idToken = account != null ? account.getIdToken() : null;
                if (idToken != null && !idToken.isEmpty()) {
                    QuadNative.onGoogleSignInResult(idToken, null);
                } else {
                    QuadNative.onGoogleSignInResult(null, "Google did not return an ID token");
                }
            } catch (ApiException e) {
                QuadNative.onGoogleSignInResult(null, "Google Sign-In failed (code " + e.getStatusCode() + ")");
            }
        }
    }
}
