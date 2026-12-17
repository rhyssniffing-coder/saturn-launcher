package dev.saturn.client;

import java.io.File;
import java.io.IOException;
import java.lang.reflect.Constructor;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Arrays;
import java.util.Map;

/** Dependency-free host regressions against the real launcher settings classes. */
public final class AndroidLauncherSettingsTest {
    private static int passed;
    private static Path fixtures;

    public static void main(String[] args) throws Exception {
        if (args.length != 1 || !Files.isDirectory(Path.of(args[0]))) {
            throw new IllegalArgumentException("Pass an existing scratch parent directory");
        }
        fixtures = Files.createTempDirectory(Path.of(args[0]), "launcher-settings-test-");
        preferencesKeepUnknownKeys();
        invalidPreferencesAreNotOverwritten();
        missingAutoJumpMatchesTheEngine();
        fieldOfViewRoundTripsAndBounds();
        writesPreserveBindingsAndVersion();
        fractionalSettingsUseValidSteps();
        rendererCapabilitiesFollowSelection();
        appearanceStaysOutOfGameSettings();
        selectedInstanceReceivesTheChange();
        renamingTheActiveInstanceKeepsItSelected();
        renamingAnotherInstanceKeepsTheSelection();
        presetsPreserveBackendAndControls();
        presetsValidateAllInputsBeforeWriting();
        unknownPresetDoesNotWrite();
        System.out.println(passed + " launcher settings regressions passed");
        System.out.println("Small test fixtures: " + fixtures);
    }

    private static Saturn app(String name) throws Exception {
        Path root = Files.createDirectory(fixtures.resolve(name));
        Constructor<Saturn> constructor = Saturn.class.getDeclaredConstructor(File.class);
        constructor.setAccessible(true);
        return constructor.newInstance(root.toFile());
    }

    private static Settings.Option option(String key) {
        for (Settings.Option option : Settings.ALL) {
            if (key.equals(option.key)) return option;
        }
        throw new AssertionError("Missing option " + key);
    }

    private static void check(boolean value, String message) {
        if (!value) throw new AssertionError(message);
    }

    private static void equal(double actual, double expected, String message) {
        check(Double.isFinite(actual) && Math.abs(actual - expected) < 0.000001,
                message + ": expected " + expected + ", got " + actual);
    }

    private static void write(File file, String text) throws IOException {
        Files.createDirectories(file.toPath().getParent());
        Files.writeString(file.toPath(), text, StandardCharsets.UTF_8);
    }

    private static void preferencesKeepUnknownKeys() throws Exception {
        Saturn app = app("preferences");
        write(app.launcherFile(), "launcherMotion=0\ncustom=value=still-here\nlauncherAccent=mint\n");
        app.setPreference("launcherMotion", "1");
        Map<String, String> saved = Saturn.readLinesChecked(app.launcherFile(), '=');
        check("1".equals(saved.get("launcherMotion")), "Preference was not saved");
        check("value=still-here".equals(saved.get("custom")), "Unknown value was lost");
        check("mint".equals(saved.get("launcherAccent")), "Other preference was lost");
        passed++;
    }

    private static void invalidPreferencesAreNotOverwritten() throws Exception {
        Saturn app = app("invalid-preferences");
        byte[] invalidUtf8 = {(byte) 0xc3, 0x28};
        Files.write(app.launcherFile().toPath(), invalidUtf8);
        boolean refused = false;
        try {
            app.setPreference("launcherMotion", "1");
        } catch (IOException expected) {
            refused = true;
        }
        check(refused, "Unreadable preferences were silently replaced");
        check(Arrays.equals(invalidUtf8, Files.readAllBytes(app.launcherFile().toPath())),
                "Unreadable original preferences changed");
        passed++;
    }

    private static void missingAutoJumpMatchesTheEngine() throws Exception {
        Saturn app = app("defaults");
        equal(Settings.value(app, option("autoJump")), 0, "Missing auto jump is off");
        equal(Settings.snapshot(app).get("autoJump"), 0, "Snapshot auto jump is off");
        check(!new File(app.gameDir(), "options.txt").exists(), "Reading defaults wrote settings");
        passed++;
    }

    private static void fieldOfViewRoundTripsAndBounds() throws Exception {
        Saturn app = app("fov");
        for (double[] sample : new double[][] {{110, 1, 110}, {-500, -1, 30},
                {Double.NaN, 0, 70}, {Double.POSITIVE_INFINITY, 0, 70}}) {
            Settings.put(app, option("fov"), sample[0]);
            Map<String, String> lines = Saturn.readLinesChecked(new File(app.gameDir(), "options.txt"), ':');
            equal(Double.parseDouble(lines.get("fov")), sample[1], "Engine FOV encoding");
            equal(Settings.value(app, option("fov")), sample[2], "FOV read-back");
        }
        passed++;
    }

    private static void writesPreserveBindingsAndVersion() throws Exception {
        Saturn app = app("preserve-options");
        File options = new File(app.gameDir(), "options.txt");
        write(options, "version:5000\ncustom:namespace:value\nkey_key.attack:\"key.mouse.left\"\n");
        Settings.put(app, option("renderDistance"), 999);
        Map<String, String> lines = Saturn.readLinesChecked(options, ':');
        check("32".equals(lines.get("renderDistance")), "Render distance not bounded");
        check("5000".equals(lines.get("version")), "Existing version was replaced");
        check("namespace:value".equals(lines.get("custom")), "Colon-containing value lost");
        check("\"key.mouse.left\"".equals(lines.get("key_key.attack")), "Key binding lost");
        passed++;
    }

    private static void fractionalSettingsUseValidSteps() throws Exception {
        Saturn app = app("steps");
        Settings.put(app, option("entityDistanceScaling"), 0.7);
        equal(Settings.value(app, option("entityDistanceScaling")), 0.75, "Entity quarter-step");
        Settings.put(app, option("maxFps"), 144);
        equal(Settings.value(app, option("maxFps")), 140, "Frame-limit ten-step");
        Settings.put(app, option("simulationDistance"), -1);
        equal(Settings.value(app, option("simulationDistance")), 5, "Simulation floor");
        passed++;
    }

    private static void rendererCapabilitiesFollowSelection() throws Exception {
        Saturn app = app("renderer");
        Settings.put(app, option("graphicsApi"), 2);
        Map<String, Double> gles = Settings.snapshot(app);
        for (String key : new String[] {"taa", "upscaling", "SATURN_GPU_CULL"}) {
            check(!Settings.supported(gles, option(key)), "GLES exposed " + key);
        }
        check(Settings.supported(gles, option("fxaa")), "GLES hid supported FXAA");
        Settings.put(app, option("graphicsApi"), 1);
        check(Settings.supported(app, option("taa")), "Vulkan TAA disabled");
        passed++;
    }

    private static void appearanceStaysOutOfGameSettings() throws Exception {
        Saturn app = app("appearance");
        Settings.put(app, option("launcherTextScale"), 123);
        equal(Settings.value(app, option("launcherTextScale")), 125, "Text-size step");
        check(app.launcherFile().isFile(), "Launcher preference was not persisted");
        check(!app.envFile().exists(), "Launcher-only preference leaked into environment");
        check(!new File(app.gameDir(), "options.txt").exists(), "Appearance changed game settings");
        passed++;
    }

    private static void selectedInstanceReceivesTheChange() throws Exception {
        Saturn app = app("instance");
        check(Instances.create(app.files(), "test-instance"), "Test instance creation failed");
        Instances.setCurrent(app.files(), "test-instance");
        Settings.put(app, option("autoJump"), 1);
        File options = new File(app.files(), "instances/test-instance/options.txt");
        check("true".equals(Saturn.readLinesChecked(options, ':').get("autoJump")),
                "Selected instance did not receive the setting");
        check(!new File(app.files(), "game/options.txt").exists(), "Default instance was modified");
        passed++;
    }

    private static void renamingTheActiveInstanceKeepsItSelected() throws Exception {
        Saturn app = app("rename-active");
        check(Instances.create(app.files(), "old-name"), "Instance creation failed");
        Instances.setCurrent(app.files(), "old-name");
        write(new File(app.gameDir(), "options.txt"), "version:5023\ncustom:preserved\n");
        check(Instances.rename(app.files(), "old-name", "new-name"), "Rename failed");
        check("new-name".equals(Instances.current(app.files())), "Renamed instance lost selection");
        check("preserved".equals(Saturn.readLinesChecked(new File(app.gameDir(), "options.txt"), ':')
                .get("custom")), "Selected instance no longer points at its settings");
        passed++;
    }

    private static void renamingAnotherInstanceKeepsTheSelection() throws Exception {
        Saturn app = app("rename-inactive");
        check(Instances.create(app.files(), "selected"), "Selected instance creation failed");
        check(Instances.create(app.files(), "other"), "Other instance creation failed");
        Instances.setCurrent(app.files(), "selected");
        check(Instances.rename(app.files(), "other", "renamed"), "Inactive rename failed");
        check("selected".equals(Instances.current(app.files())), "Inactive rename changed selection");
        passed++;
    }

    private static void presetsPreserveBackendAndControls() throws Exception {
        Saturn app = app("preset");
        File graphics = new File(app.gameDir(), "saturn-graphics.txt");
        File options = new File(app.gameDir(), "options.txt");
        write(graphics, "graphicsApi:opengl\ncustomGraphics:preserved\n");
        write(options, "version:5000\nautoJump:false\nmouseSensitivity:0.23\n");
        Settings.applyPreset(app, "mobile");
        Map<String, String> savedGraphics = Saturn.readLinesChecked(graphics, ':');
        Map<String, String> savedOptions = Saturn.readLinesChecked(options, ':');
        check("opengl".equals(savedGraphics.get("graphicsApi")), "Preset changed backend");
        check("preserved".equals(savedGraphics.get("customGraphics")), "Preset lost unknown key");
        check("0.23".equals(savedOptions.get("mouseSensitivity")), "Preset changed controls");
        check("false".equals(savedOptions.get("autoJump")), "Preset changed auto jump");
        equal(Settings.value(app, option("renderDistance")), 6, "Mobile render distance");
        equal(Settings.value(app, option("uploadBudgetKiB")), 2048, "Mobile upload budget");
        passed++;
    }

    private static void presetsValidateAllInputsBeforeWriting() throws Exception {
        Saturn app = app("invalid-preset-input");
        File options = new File(app.gameDir(), "options.txt");
        File graphics = new File(app.gameDir(), "saturn-graphics.txt");
        write(options, "version:5000\nrenderDistance:9\ncustom:untouched\n");
        byte[] original = Files.readAllBytes(options.toPath());
        byte[] invalidUtf8 = {(byte) 0xc3, 0x28};
        Files.write(graphics.toPath(), invalidUtf8);
        boolean refused = false;
        try {
            Settings.applyPreset(app, "mobile");
        } catch (IOException expected) {
            refused = true;
        }
        check(refused, "Preset accepted unreadable graphics settings");
        check(Arrays.equals(original, Files.readAllBytes(options.toPath())),
                "Preset changed options before validating graphics");
        check(Arrays.equals(invalidUtf8, Files.readAllBytes(graphics.toPath())),
                "Preset replaced unreadable graphics");
        passed++;
    }

    private static void unknownPresetDoesNotWrite() throws Exception {
        Saturn app = app("unknown-preset");
        boolean refused = false;
        try {
            Settings.applyPreset(app, "nonexistent");
        } catch (IOException expected) {
            refused = true;
        }
        check(refused, "Unknown preset accepted");
        check(!app.gameDir().exists(), "Unknown preset wrote files");
        passed++;
    }
}
