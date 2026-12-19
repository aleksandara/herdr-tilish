Output "/out/demo.gif"

Set Shell "bash"
Set FontSize 16
Set Width 1280
Set Height 740
Set Padding 12
Set Framerate 24
Set TypingSpeed 40ms
Set Theme "Catppuccin Mocha"

Hide
Type "cd /demo-repo && herdr --session demo"
Enter
Sleep 2.2s
# Dismiss first-run welcome dialog & integrations modal
Enter
Sleep 0.6s
Escape
Sleep 0.6s
Show

# Wait while drive-demo.sh invokes real herdr-tilish plugin actions live
Sleep 15.5s
