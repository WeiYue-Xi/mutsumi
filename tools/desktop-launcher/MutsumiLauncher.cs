using System;
using System.ComponentModel;
using System.Diagnostics;
using System.IO;
using System.Reflection;
using System.Windows.Forms;

[assembly: AssemblyTitle("若叶睦桌宠")]
[assembly: AssemblyProduct("若叶睦桌宠")]
[assembly: AssemblyVersion(MutsumiLauncher.Version)]
[assembly: AssemblyFileVersion(MutsumiLauncher.Version)]
[assembly: AssemblyInformationalVersion(MutsumiLauncher.Version)]

internal static class MutsumiLauncher
{
    internal const string Version = "2.4.1";
    private const string Target = @"E:\Desktop-Mutsumi\BongoCat\target\debug\bongocat-app.exe";

    [STAThread]
    private static int Main()
    {
        try
        {
            // Let Windows apply the pet's existing compatibility and UAC settings.
            using (Process.Start(new ProcessStartInfo(Target)
            {
                WorkingDirectory = Path.GetDirectoryName(Target),
                UseShellExecute = true
            })) { }
            return 0;
        }
        catch (Win32Exception error)
        {
            if (error.NativeErrorCode != 1223) // The user cancelled the prompt.
            {
                MessageBox.Show("无法启动桌宠。\n" + Target + "\n" + error.Message,
                    "若叶睦桌宠", MessageBoxButtons.OK, MessageBoxIcon.Error);
            }
            return 1;
        }
    }
}
