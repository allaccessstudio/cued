-- Cued: list a deck's slides (one line each: the first shape's text, usually
-- the title; empty when there is none) via PowerPoint for Mac.
on run argv
	set deckPath to item 1 of argv
	set out to {}
	tell application "Microsoft PowerPoint"
		open (POSIX file deckPath)
		set pres to active presentation
		repeat with j from 1 to (count of slides of pres)
			set t to ""
			try
				set t to content of text range of text frame of shape 1 of slide j of pres
			end try
			set end of out to t
		end repeat
		close pres saving no
	end tell
	set AppleScript's text item delimiters to linefeed
	return out as text
end run
