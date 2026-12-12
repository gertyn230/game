package quad_native;

import android.view.Surface;

public class QuadNative {
    static {
        System.loadLibrary("client");
    }

    public static native void activityOnCreate(Object activity);
    public static native void activityOnResume();
    public static native void activityOnPause();
    public static native void activityOnDestroy();

    public static native void surfaceOnSurfaceCreated(Surface surface);
    public static native void surfaceOnSurfaceDestroyed(Surface surface);
    public static native void surfaceOnSurfaceChanged(Surface surface, int width, int height);

    public static native void surfaceOnTouch(int id, int touchType, float x, float y);
    public static native void surfaceOnKeyDown(int keycode);
    public static native void surfaceOnKeyUp(int keycode);
    public static native void surfaceOnCharacter(int character);

    public static native void onGoogleSignInResult(String idToken, String error);
}
