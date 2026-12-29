pub const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
pub const DAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct Month {
    pub year: i32,
    pub number: i32,
}
impl Default for Month {
    fn default() -> Self {
        Self {
            year: 2000,
            number: 1,
        }
    }
}
impl Month {
    pub fn shift(self, n: i32) -> Self {
        let index = (self.year * 12 + self.number - 1 + n).clamp(12, 9999 * 12 + 11);
        Self {
            year: index / 12,
            number: index % 12 + 1,
        }
    }
    pub fn name(self) -> &'static str {
        MONTHS[(self.number - 1) as usize]
    }
    pub fn len(self) -> i32 {
        match self.number {
            2 if self.year % 4 == 0 && (self.year % 100 != 0 || self.year % 400 == 0) => 29,
            2 => 28,
            4 | 6 | 9 | 11 => 30,
            _ => 31,
        }
    }
    // January 1 of the first Gregorian year is a Monday.
    fn start(self, monday: bool) -> i32 {
        let y = self.year - 1;
        let prior = (1..self.number)
            .map(|number| Self { number, ..self }.len())
            .sum::<i32>();
        (365 * y + y / 4 - y / 100 + y / 400 + prior + i32::from(!monday)) % 7
    }
    pub fn grid(self, monday: bool) -> [(i32, bool); 42] {
        let first = self.start(monday);
        let last = self.len();
        let previous = if self.number == 1 {
            31
        } else {
            self.shift(-1).len()
        };
        std::array::from_fn(|i| {
            let day = i as i32 + 1 - first;
            if day <= 0 {
                (previous + day, false)
            } else if day > last {
                (day - last, false)
            } else {
                (day, true)
            }
        })
    }
}

#[derive(Default)]
pub struct Calendar {
    pub month: Month,
    pub day: i32,
    pub weekday: usize,
    pub browsing: Option<Month>,
    pub hour: u16,
    pub minute: u16,
    pub second: u16,
}
impl Calendar {
    pub fn visible(&self) -> Month {
        self.browsing.unwrap_or(self.month)
    }
    pub fn advance(&mut self, n: i32) {
        let m = self.visible().shift(n);
        self.browsing = (m != self.month).then_some(m);
    }
    pub fn date(&self) -> String {
        format!("{}, {} {}", DAYS[self.weekday], self.month.name(), self.day)
    }
    pub fn clock(&self, half: bool, seconds: bool) -> String {
        let mut s = if half {
            format!("{}:{:02}", (self.hour + 11) % 12 + 1, self.minute)
        } else {
            format!("{:02}:{:02}", self.hour, self.minute)
        };
        if seconds {
            s.push_str(&format!(":{:02}", self.second));
        }
        if half {
            s.push_str(if self.hour < 12 { " AM" } else { " PM" });
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dates_and_weeks() {
        let december = Month {
            year: 2026,
            number: 12,
        };
        assert_eq!(december.grid(true)[1], (1, true));
        assert_eq!(december.grid(false)[30], (29, true));
        assert_eq!(
            december.shift(1),
            Month {
                year: 2027,
                number: 1
            }
        );
        assert_eq!(december.shift(1).shift(-1), december);
        for (year, days) in [(1900, 28), (2000, 29), (2024, 29), (2100, 28)] {
            assert_eq!(Month { year, number: 2 }.len(), days);
        }
        for i in 0..4800 {
            let m = december.shift(i);
            for monday in [true, false] {
                let cells = m.grid(monday);
                assert_eq!(cells.iter().filter(|c| c.1).count(), m.len() as usize);
                assert_eq!((m.start(monday) + m.len()) % 7, m.shift(1).start(monday));
            }
        }
    }
    #[test]
    fn midnight_and_noon() {
        let mut t = Calendar::default();
        assert_eq!(t.clock(true, true), "12:00:00 AM");
        t.hour = 12;
        assert_eq!(t.clock(true, false), "12:00 PM");
        t.hour = 23;
        t.minute = 59;
        t.second = 58;
        assert_eq!(t.clock(false, true), "23:59:58");
        assert_eq!(t.clock(true, true), "11:59:58 PM");
    }
}
