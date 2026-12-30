Distill any subject into an interactive Den atlas

Ask what someone should be able to recreate or decide. Freeze the authorized
inputs. Pin commits and submodules for code, or cite a version, date, digest
or time range. Inventory every item. Give each one a home and list omissions.
Exclude private data and raw transcripts.

In a fresh directory named for the subject, write one .den recipe per part.
Use letters, numbers, _ or - in filenames. Start with System.den. Capture each
part's purpose, dependencies, essential rule, failure case and reproduction
check. Separate observed results from inferences and open questions.

System.den
module recipes.System
recipe System {
  title "Midnight radio"
  link "Mix.den"
  body "Replay the last show from the same recordings. Check for missing tracks."
}

Mix.den
module recipes.Mix
recipe Mix {
  title "Keep the host audible"
  evidence "Show 04, 00:18–00:32, host enters over the track"
  body "Lower music under speech. Replay the overlap with and without the fade. Listening test pending."
}

Write a link per dependency and an evidence line per source location. Include
rebuild instructions, compare the inventory to the originals, check every link
and try a broken control. From the parent directory, substitute your folder for SUBJECT.

bboxy450-den check SUBJECT
bboxy450-den distill SUBJECT --out atlas.html

Open the standalone HTML, find a source and follow a dependency. Give the user
the records and the report. Review both before sharing. Every record is embedded.
