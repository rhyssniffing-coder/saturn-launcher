package dev.saturn.client;

import android.content.Context;
import android.content.Intent;
import android.content.pm.ApplicationInfo;
import android.content.pm.PackageManager;
import android.content.pm.ResolveInfo;
import java.util.ArrayList;
import java.util.List;

/**
 * The Java-capable launchers already on this device.
 *
 * Saturn is a native port of one Minecraft version, and that is the honest limit of what
 * PLAY can start here. Every other version, and every loader whose profile is made of
 * Java, needs a runtime this APK does not carry. PojavLauncher and its forks do carry one,
 * they are on the Play Store and F-Droid, and they read the same control-layout format this
 * launcher now writes - so the useful thing Saturn can do for a profile it cannot start is
 * to fetch it, keep it in the same folder layout, and hand the launch over.
 *
 * A runner is matched by its own package id and by having a launch intent. It used to be
 * matched by an activity named `net.kdt.pojavlaunch.MainActivity`, on the theory that
 * forks kept Pojav's entry point when they changed their own ids. Zalith Launcher 2 did
 * not: it is `com.movtery.zalithlauncher.v2` with `...ui.activities.MainActivity`, so a
 * perfectly good Java launcher sitting on the phone was invisible here and the player was
 * told their version could not be started. The package id is the thing we actually know;
 * an app's internal class names are not ours to depend on.
 */
public final class JavaRunners {
    /** One runner, as it can be shown and started. */
    public static final class Runner {
        public final String packageName;
        public final String label;

        Runner(String packageName, String label) {
            this.packageName = packageName;
            this.label = label;
        }
    }

    /**
     * The ids this launcher asks about, in the order a player would pick them.
     *
     * Each one also needs its own `<queries>` entry in the manifest: on Android 11 and
     * later a package that is not declared there simply is not there, however well the
     * code looks for it.
     */
    private static final String[] CANDIDATES = {
        "net.kdt.pojavlaunch",
        "com.movtery.zalithlauncher.v2",
        "com.movtery.zalithlauncher",
        "com.zalith.launcher",
        "com.zalithart.launcher",
        "com.foldcraft.launcher",
        "org.pojavlauncher",
    };

    private JavaRunners() {
    }

    /**
     * Every Java launcher on the device, best first.
     *
     * `QUERY_ALL_PACKAGES` is not asked for: an app that wants to see the whole installed
     * list to find one thing is asking for more than it needs. Each candidate is queried by
     * name instead, and having a launch intent is the whole test - an installed fork that
     * renames its internals stays a fork.
     */
    public static List<Runner> detect(Context context) {
        List<Runner> found = new ArrayList<>();
        PackageManager pm = context.getPackageManager();
        for (String candidate : CANDIDATES) {
            try {
                Intent launch = pm.getLaunchIntentForPackage(candidate);
                if (launch == null) {
                    continue;
                }
                ApplicationInfo app = pm.getApplicationInfo(candidate, 0);
                found.add(new Runner(candidate, pm.getApplicationLabel(app).toString()));
            } catch (PackageManager.NameNotFoundException absent) {
                // Not installed, which is the common answer and not a failure.
            } catch (Exception unreadable) {
                // A package that will not answer is treated as absent rather than as a
                // reason to stop looking.
            }
        }
        return found;
    }

    /**
     * Start the runner, without assuming anything about what it does next.
     *
     * A profile is not launched *through* these apps by any public intent - they read their
     * own instance folder when they open - so this brings the app up and leaves the player
     * to choose the version inside it. That is a worse experience than a direct launch and
     * it is stated as such in the dialog that offers it, rather than hidden behind a button
     * that looks like PLAY.
     */
    public static boolean open(Context context, Runner runner) {
        Intent launch = context.getPackageManager().getLaunchIntentForPackage(
                runner.packageName);
        if (launch == null) {
            return false;
        }
        launch.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
        context.startActivity(launch);
        return true;
    }

    /** Whether any runner is on the device, which decides what the picker can promise. */
    public static boolean any(Context context) {
        return !detect(context).isEmpty();
    }
}
