# The texts of the frame of the UI, of its search and of what every screen shares (MG-REQ-1318).

## The frame

frame-title = { $piece } · { $project } · Mergus
frame-sections = Sections
frame-more = More
frame-opening = Opening your project…
frame-open = { $count ->
    [one] 1 open
   *[other] { $count } open
  }
frame-look = Look
frame-unreached = Mergus does not answer
frame-unreached-more = Check that mergus ui is still running in its terminal. This page tries again by itself.
frame-signed-out = This page needs a new address
frame-signed-out-more = Press Enter in the terminal where mergus ui runs, and open the address it prints.
frame-none = No section works yet
frame-none-more = This build of Mergus has none. Use the commands of the terminal, such as mergus status.
frame-missing = This address shows nothing
frame-missing-more = Its link is not complete, or what it showed is not in this project.
frame-first = Go to { $section }
frame-unsaved = What you did not save here is lost.
frame-lose = Leave without saving
frame-cancel = Cancel
frame-stay = Stay
frame-from = This question is from { $piece }, a part of { $module }.
piece-failed = This part did not open
piece-failed-more = The rest of the page works. Open it again and, if it fails again, update Mergus.

## The search

search = Search
search-hint = A table, a column, a run, an action…
search-none = Nothing has that name
search-none-more = Write another part of the name.
search-failed = The project did not answer. These are only the sections and the actions.
search-found = { $count ->
    [one] 1 result
   *[other] { $count } results
  }
kind-source = Source
kind-raw = Raw table
kind-model = Model
kind-gold = Gold table
kind-column = Column
kind-run = Run
kind-incident = Incident
kind-environment = Environment
kind-section = Section
kind-action = Action

## What a person may do: the titles and descriptions of the manifest

permission-view = Look
permission-view-more = See everything the project shows. It changes nothing.
permission-operate = Run
permission-operate-more = Run and load again, stop, retry, and publish a file.
permission-change = Change
permission-change-more = Edit models, store a secret and decide what is personal data.
permission-promote = Promote
permission-promote-more = Promote an environment and roll it back.

## What every screen shares

retry = Try again
unknown = Not known: { $reason }
part-stale = No connection since { $time }
time-utc = Show it in UTC
time-project = Show it in the time of the project
scope-published = Published { $time }, { $ago }
scope-unpublished = Never published
scope-past = As it was on { $time }. Back to now
copy-by-hand = The browser did not copy it. The text is selected: press Ctrl+C, or Cmd+C on a Mac.
error-unknown = Something failed inside Mergus
error-unknown-more = Try again. If it fails again, read what the terminal of mergus ui says.
error-unreached = Mergus does not answer
error-unreached-more = Check that mergus ui is still running in its terminal, and try again.
file-place = Put the file in { $folder }, or run this in the terminal:

## The states and the components that the catalog shows with those of `components.ftl`

catalog-times = Times
catalog-scopes = What the screen looks at
catalog-stale = Without connection
catalog-past = Another time

## The example sections of the tests

sample-incidents = Incidents
sample-connections = Connections
sample-models = Models
sample-settings = Settings
sample-runs-more = Your runs show up here.
sample-run-now = Run now
sample-run-question = Run every table now?
