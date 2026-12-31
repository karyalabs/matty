# Dates. The day's place in a date is the user's choice in Settings, so each
# order has its line.

day-today = Today
day-yesterday = Yesterday

month-1 = January
month-2 = February
month-3 = March
month-4 = April
month-5 = May
month-6 = June
month-7 = July
month-8 = August
month-9 = September
month-10 = October
month-11 = November
month-12 = December

month-short-1 = Jan
month-short-2 = Feb
month-short-3 = Mar
month-short-4 = Apr
month-short-5 = May
month-short-6 = Jun
month-short-7 = Jul
month-short-8 = Aug
month-short-9 = Sep
month-short-10 = Oct
month-short-11 = Nov
month-short-12 = Dec

# Sunday is 0.
weekday-0 = Sunday
weekday-1 = Monday
weekday-2 = Tuesday
weekday-3 = Wednesday
weekday-4 = Thursday
weekday-5 = Friday
weekday-6 = Saturday

weekday-short-0 = Sun
weekday-short-1 = Mon
weekday-short-2 = Tue
weekday-short-3 = Wed
weekday-short-4 = Thu
weekday-short-5 = Fri
weekday-short-6 = Sat

# The heads of a calendar's columns.
weekday-min-0 = Su
weekday-min-1 = Mo
weekday-min-2 = Tu
weekday-min-3 = We
weekday-min-4 = Th
weekday-min-5 = Fr
weekday-min-6 = Sa

# "December 16", "December 16, 2026", "16 December" and "16 December 2026".
date-month-first = { $month } { $day }
date-month-first-year = { $month } { $day }, { $year }
date-day-first = { $day } { $month }
date-day-first-year = { $day } { $month } { $year }

# "Wednesday, December 16"; the date is one of the four above, or 2026-12-16.
date-on-weekday = { $weekday }, { $date }

# "Dec 16", "16 Dec", "Wed Dec 16" and "Dec 2025".
date-short-month-first = { $month } { $day }
date-short-day-first = { $day } { $month }
date-short-on-weekday = { $weekday } { $date }
date-short-month-year = { $month } { $year }

# A time on a twelve-hour clock, such as 8:02 PM.
time-am = { $time } AM
time-pm = { $time } PM
