-- Cued: render one slide of a PowerPoint deck (with its transition and
-- animations) to a movie, using PowerPoint for Mac. Run by Cued as
--   osascript export_slide.applescript <deckCopy> <slideIndex> <outFile> <clickGap> <tail>
-- on a private copy of the deck (the original is never touched).
-- Same approach as export.ps1: only slides i-1 and i are visible; slide i-1 is
-- a still frame (no animations, no transition, 0 s) so the movie plays slide
-- i's real transition out of the previous slide.
on run argv
	set deckPath to item 1 of argv
	set i to (item 2 of argv) as integer
	set outPath to item 3 of argv
	set clickGap to (item 4 of argv) as real
	set tailSecs to (item 5 of argv) as real
	tell application "Microsoft PowerPoint"
		open (POSIX file deckPath)
		set pres to active presentation
		set n to count of slides of pres
		repeat with j from 1 to n
			set t to slide show transition of slide j of pres
			set hidden of t to not (j is i or j is (i - 1))
		end repeat
		if i > 1 then
			set p to slide (i - 1) of pres
			try
				set seqRef to main sequence of timeline of p
				repeat with k from (count of effects of seqRef) to 1 by -1
					delete effect k of seqRef
				end repeat
			end try
			try
				set entry effect of slide show transition of p to entry effect none
			end try
			set advance on time of slide show transition of p to true
			set advance time of slide show transition of p to 0
		end if
		set c to slide i of pres
		try
			set seqRef to main sequence of timeline of c
			repeat with k from 1 to (count of effects of seqRef)
				set tm to timing of effect k of seqRef
				if trigger type of tm is trigger on page click then
					set trigger type of tm to trigger after previous
					if k > 1 then set trigger delay time of tm to clickGap
				end if
			end repeat
		end try
		set advance on time of slide show transition of c to true
		set advance time of slide show transition of c to tailSecs
		save pres in (POSIX file outPath) as save as movie
		close pres saving no
	end tell
	return outPath
end run
