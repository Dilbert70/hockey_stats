use std::{
    io,
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use crossterm::{
    event::{self, Event, KeyCode, KeyEventKind},
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use ratatui::{
    Terminal,
    backend::CrosstermBackend,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{
        Block, Borders, Cell, Clear, List, ListItem, ListState, Paragraph, Row, Table, TableState,
        Wrap,
    },
};
use scraper::{ElementRef, Html, Selector};

const BASE_URL: &str = "https://stats.swehockey.se";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum League {
    Shl,
    HockeyAllsvenskan,
    Sdhl,
}

const LEAGUES: [League; 3] = [League::Shl, League::HockeyAllsvenskan, League::Sdhl];

impl League {
    fn name(self) -> &'static str {
        match self {
            Self::Shl => "SHL",
            Self::HockeyAllsvenskan => "HockeyAllsvenskan",
            Self::Sdhl => "SDHL",
        }
    }

    fn description(self) -> &'static str {
        match self {
            Self::Shl => "Svenska Hockeyligan (14 lag)",
            Self::HockeyAllsvenskan => "HockeyAllsvenskan (14 lag)",
            Self::Sdhl => "Svenska Damhockeyligan (10 lag)",
        }
    }

    fn badge(self) -> &'static str {
        match self {
            Self::Shl => " SHL ",
            Self::HockeyAllsvenskan => " HockeyAllsvenskan ",
            Self::Sdhl => " SDHL ",
        }
    }

    fn table_tab_label(self) -> &'static str {
        match self {
            Self::Shl => "SHL-TABELL",
            Self::HockeyAllsvenskan => "HA-TABELL",
            Self::Sdhl => "SDHL-TABELL",
        }
    }

    fn link_label(self) -> &'static str {
        match self {
            Self::Shl => "shl",
            Self::HockeyAllsvenskan => "hockeyallsvenskan",
            Self::Sdhl => "sdhl",
        }
    }

    fn team_count(self) -> usize {
        match self {
            Self::Shl | Self::HockeyAllsvenskan => 14,
            Self::Sdhl => 10,
        }
    }

    fn standings_separators(self) -> &'static [usize] {
        match self {
            Self::Shl | Self::HockeyAllsvenskan => &[6, 10, 12],
            Self::Sdhl => &[8],
        }
    }

    fn known_seasons(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Self::Shl => &[
                ("20961", "2026-27 - SHL"),
                ("18263", "2025-26 - SHL"),
                ("15977", "2024-25 - SHL"),
                ("14677", "2023-24 - SHL"),
                ("13469", "2022-23 - SHL"),
                ("12318", "2021-22 - SHL"),
                ("11450", "2020-21 - SHL"),
            ],
            Self::HockeyAllsvenskan => &[
                ("20962", "2026-27 - HockeyAllsvenskan"),
                ("18266", "2025-26 - HockeyAllsvenskan"),
                ("15986", "2024-25 - HockeyAllsvenskan"),
                ("14678", "2023-24 - HockeyAllsvenskan"),
                ("13470", "2022-23 - HockeyAllsvenskan"),
                ("12320", "2021-22 - HockeyAllsvenskan"),
                ("11449", "2020-21 - HockeyAllsvenskan"),
            ],
            Self::Sdhl => &[
                ("20960", "2026-27 - SDHL"),
                ("18267", "2025-26 - SDHL"),
                ("16027", "2024-25 - SDHL"),
                ("14687", "2023-24 - SDHL"),
                ("13471", "2022-23 - SDHL"),
                ("12317", "2021-22 - SDHL"),
                ("11495", "2020-21 - SDHL"),
            ],
        }
    }
}

#[derive(Clone)]
struct Record(Vec<String>);

struct Data {
    games: Vec<Record>,
    games_boundary: usize,
    players: Vec<Record>,
    goalies: Vec<Record>,
    standings: Vec<Record>,
    last_ten: Vec<Record>,
    season: String,
}

#[derive(Clone)]
struct Season {
    id: String,
    label: String,
}

enum UiExit {
    Quit,
    ChangeLeague,
}

fn http_client() -> Result<reqwest::blocking::Client> {
    Ok(reqwest::blocking::Client::builder()
        .user_agent("hockey_stats/0.1 (terminal statistics viewer)")
        .timeout(Duration::from_secs(20))
        .build()?)
}

fn fetch_table(league: League, url: &str, preferred: &[&str]) -> Result<(String, Vec<Record>)> {
    let client = http_client()?;
    let body = client.get(url).send()?.error_for_status()?.text()?;
    let document = Html::parse_document(&body);
    let title_sel = Selector::parse("h1, h2").unwrap();
    let needle = league.link_label();
    let title = document
        .select(&title_sel)
        .map(|e| e.text().collect::<String>())
        .find(|s| s.to_lowercase().contains(needle))
        .unwrap_or_else(|| league.name().into());
    let table_sel = Selector::parse("table").unwrap();
    let row_sel = Selector::parse("tr").unwrap();
    let cell_sel = Selector::parse("th, td").unwrap();
    let mut candidates = Vec::new();
    for table in document.select(&table_sel) {
        let rows: Vec<Record> = table
            .select(&row_sel)
            .map(|row| {
                Record(
                    row.select(&cell_sel)
                        .map(|cell| {
                            cell.text()
                                .collect::<String>()
                                .split_whitespace()
                                .collect::<Vec<_>>()
                                .join(" ")
                        })
                        .collect(),
                )
            })
            .filter(|r| !r.0.is_empty())
            .collect();
        if rows.len() > 1 {
            candidates.push(rows);
        }
    }
    let rows = candidates
        .into_iter()
        .enumerate()
        .max_by_key(|(index, rows)| {
            let header = rows[0].0.join(" ").to_lowercase();
            (
                preferred
                    .iter()
                    .filter(|word| header.contains(**word))
                    .count(),
                std::cmp::Reverse(*index),
            )
        })
        .map(|(_, rows)| rows)
        .context("Hittade ingen statistiktabell på sidan")?;
    let records = rows
        .into_iter()
        .skip(1)
        .filter(|r| !r.0.is_empty())
        .collect();
    Ok((title, records))
}

fn current_league_id(league: League) -> Result<String> {
    let body = http_client()?
        .get(BASE_URL)
        .send()?
        .error_for_status()?
        .text()?;
    let document = Html::parse_document(&body);
    // The league link on the start page points to Overview or Live depending on the league;
    // both routes carry the season ID as the trailing path segment.
    let links = Selector::parse("a[href*='/ScheduleAndResults/']").unwrap();
    let target = league.link_label();
    document
        .select(&links)
        .find_map(|link| {
            let label = link.text().collect::<String>().trim().to_lowercase();
            if label != target {
                return None;
            }
            link.value()
                .attr("href")?
                .trim_end_matches('/')
                .rsplit('/')
                .next()
                .filter(|id| !id.is_empty() && id.chars().all(|ch| ch.is_ascii_digit()))
                .map(str::to_owned)
        })
        .with_context(|| {
            format!(
                "Kunde inte hitta aktuell {}-säsong på stats.swehockey.se",
                league.name()
            )
        })
}

fn available_seasons(league: League, current_id: &str) -> Result<Vec<Season>> {
    let url = format!("{BASE_URL}/ScheduleAndResults/Overview/{current_id}");
    let body = http_client()?.get(url).send()?.error_for_status()?.text()?;
    let document = Html::parse_document(&body);
    let options = Selector::parse("select option").unwrap();
    let mut seasons = Vec::new();
    for option in document.select(&options) {
        let label = option
            .text()
            .collect::<String>()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if !label.contains(league.name()) || !label.chars().take(4).all(|ch| ch.is_ascii_digit()) {
            continue;
        }
        let Some(value) = option.value().attr("value") else {
            continue;
        };
        let id = value
            .trim_end_matches('/')
            .rsplit('/')
            .next()
            .unwrap_or(value);
        if !id.chars().all(|ch| ch.is_ascii_digit()) {
            continue;
        }
        if !seasons.iter().any(|season: &Season| season.id == id) {
            seasons.push(Season {
                id: id.to_owned(),
                label,
            });
        }
    }
    // Swehockey's season selector omits league names or points to playoff/qualifier stages
    // for historical seasons. Keep the known regular-season overview IDs available.
    for &(id, label) in league.known_seasons() {
        if !seasons.iter().any(|season| season.id == id) {
            seasons.push(Season {
                id: id.into(),
                label: label.into(),
            });
        }
    }
    if !seasons.iter().any(|season| season.id == current_id) {
        seasons.push(Season {
            id: current_id.to_owned(),
            label: format!("Aktuell {} ({current_id})", league.name()),
        });
    }
    seasons.sort_by(|a, b| b.label.cmp(&a.label));
    Ok(seasons)
}

fn fetch_data(league: League, season: &Season) -> Result<Data> {
    let season_id = &season.id;
    let games_url = format!("{BASE_URL}/ScheduleAndResults/Schedule/{season_id}");
    let players_url = format!("{BASE_URL}/Teams/Info/PlayersByTeam/{season_id}");
    let standings_url = format!("{BASE_URL}/ScheduleAndResults/Standings/{season_id}");
    let (_, all_games) = fetch_table(league, &games_url, &["date", "game", "result"])
        .context("Kunde inte hämta matchinformation")?;
    let (games, games_boundary) = all_season_games(all_games);
    let (_, standings) = fetch_table(league, &standings_url, &["rk", "team", "gp", "gd", "tp"])
        .with_context(|| format!("Kunde inte hämta {}-tabellen", league.name()))?;
    // Standings-sidan innehåller även hemma, borta och senaste matcher.
    // Den första kompletta rankingen är totalställningen för grundserien.
    let standings = normalize_standings(standings, league.team_count());
    let team_names: Vec<String> = standings
        .iter()
        .filter_map(|row| row.0.get(1).cloned())
        .collect();
    let players = fetch_all_players(league, &players_url, &team_names)
        .context("Kunde inte hämta hela spelartruppen")?;
    let goalies = fetch_goalies(league, &players_url, &team_names)
        .context("Kunde inte hämta målvaktsstatistik")?;
    let last_ten = build_last_ten_table(&standings, &games);
    Ok(Data {
        games,
        games_boundary,
        players,
        goalies,
        standings,
        last_ten,
        season: season.label.clone(),
    })
}

fn fetch_live_games(season_id: &str, teams: &[String]) -> Result<Vec<Record>> {
    let url = format!("{BASE_URL}/ScheduleAndResults/Live/{season_id}");
    let body = http_client()?
        .get(&url)
        .send()?
        .error_for_status()?
        .text()?;
    let document = Html::parse_document(&body);
    let selector = Selector::parse("div, li, tr, article, section").unwrap();
    let mut games = Vec::new();
    let mut seen = std::collections::HashSet::new();

    for element in document.select(&selector) {
        let text = element.text().collect::<Vec<_>>().join(" ");
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if text.len() > 500 {
            continue;
        }
        let participating: Vec<&String> = teams
            .iter()
            .filter(|team| text.contains(team.as_str()))
            .collect();
        if participating.len() != 2 {
            continue;
        }
        let lower = text.to_lowercase();
        let active = [
            "period",
            "intermission",
            "overtime",
            "shootout",
            "pågår",
            "paus",
        ]
        .iter()
        .any(|marker| lower.contains(marker));
        if !active {
            continue;
        }
        let words: Vec<&str> = text.split_whitespace().collect();
        let mut score = None;
        for (index, word) in words.iter().enumerate() {
            let candidate = word.trim_matches(|ch: char| matches!(ch, '(' | ')' | '[' | ']'));
            if is_score(candidate) {
                score = Some(candidate.to_owned());
                break;
            }
            if index + 2 < words.len()
                && words[index].parse::<u16>().is_ok()
                && words[index + 1] == "-"
                && words[index + 2].parse::<u16>().is_ok()
            {
                score = Some(format!("{}-{}", words[index], words[index + 2]));
                break;
            }
        }
        let Some(score) = score else { continue };
        let home = participating[0].as_str();
        let away = participating[1].as_str();
        if !seen.insert((home.to_owned(), away.to_owned(), score.clone())) {
            continue;
        }
        let status = words
            .iter()
            .position(|word| {
                let word = word.to_lowercase();
                word.contains("period")
                    || word.contains("intermission")
                    || word.contains("overtime")
                    || word.contains("shootout")
                    || word.contains("paus")
            })
            .map(|index| words[index..].join(" "))
            .unwrap_or_else(|| "Pågår".to_owned());
        games.push(Record(vec![format!("{home} - {away}"), score, status]));
    }
    Ok(games)
}

fn extract_page_teams(document: &Html, standings_teams: &[String]) -> Vec<String> {
    let team_set: std::collections::HashSet<&str> =
        standings_teams.iter().map(String::as_str).collect();
    let link_sel = Selector::parse("a").unwrap();
    let mut page_teams = Vec::new();
    for link in document.select(&link_sel) {
        let team = link.text().collect::<String>().trim().to_owned();
        if team_set.contains(team.as_str()) && !page_teams.contains(&team) {
            page_teams.push(team);
        }
    }
    page_teams
}

fn extract_direct_table_rows(
    table: ElementRef<'_>,
    row_sel: &Selector,
    cell_sel: &Selector,
) -> Vec<Vec<String>> {
    table
        .select(row_sel)
        .filter(|row| {
            row.ancestors()
                .filter_map(ElementRef::wrap)
                .find(|ancestor| ancestor.value().name() == "table")
                .is_some_and(|ancestor| ancestor.id() == table.id())
        })
        .map(|row| {
            row.select(cell_sel)
                .filter(|cell| {
                    cell.ancestors()
                        .filter_map(ElementRef::wrap)
                        .find(|ancestor| ancestor.value().name() == "tr")
                        .is_some_and(|ancestor| ancestor.id() == row.id())
                })
                .map(|cell| {
                    cell.text()
                        .collect::<String>()
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .collect::<Vec<String>>()
        })
        .filter(|row| !row.is_empty())
        .collect()
}

fn fetch_all_players(league: League, url: &str, standings_teams: &[String]) -> Result<Vec<Record>> {
    let body = http_client()?.get(url).send()?.error_for_status()?.text()?;
    let document = Html::parse_document(&body);
    let table_sel = Selector::parse("table").unwrap();
    let row_sel = Selector::parse("tr").unwrap();
    let cell_sel = Selector::parse("th, td").unwrap();
    let page_teams = extract_page_teams(&document, standings_teams);

    let mut player_tables: Vec<Vec<Vec<String>>> = Vec::new();
    let mut first_players = std::collections::HashSet::new();
    for table in document.select(&table_sel) {
        let rows = extract_direct_table_rows(table, &row_sel, &cell_sel);
        // Lagtabellen har: rank, tröjnummer, namn, position, GP, G, A, TP.
        let data_rows: Vec<Vec<String>> = rows
            .into_iter()
            .filter(|row| {
                row.len() >= 8
                    && row[0].parse::<usize>().is_ok()
                    && !row[2].is_empty()
                    && (4..=7).all(|i| row[i].parse::<i32>().is_ok())
            })
            .collect();
        if data_rows.is_empty() || data_rows.len() > 65 {
            continue;
        }
        let first_name = data_rows[0][2].clone();
        if first_players.insert(first_name) {
            player_tables.push(data_rows);
        }
    }
    if player_tables.is_empty() {
        anyhow::bail!("Hittade inga lagtabeller för spelarstatistik");
    }
    let mut players = Vec::new();
    for (team_index, rows) in player_tables
        .into_iter()
        .take(standings_teams.len())
        .enumerate()
    {
        let team = page_teams
            .get(team_index)
            .or_else(|| standings_teams.get(team_index))
            .with_context(|| {
                format!(
                    "Kunde inte koppla spelarlistan till {}-lagen",
                    league.name()
                )
            })?;
        for row in rows {
            let games = row[4].parse::<f64>().unwrap_or_default();
            let average = |index: usize| {
                let total = row[index].parse::<f64>().unwrap_or_default();
                if games > 0.0 {
                    format!("{:.2}", total / games)
                } else {
                    "0.00".to_owned()
                }
            };
            players.push(Record(vec![
                (players.len() + 1).to_string(),
                row[2].clone(),
                team.clone(),
                row[4].clone(),
                row[5].clone(),
                row[6].clone(),
                row[7].clone(),
                row.get(11).cloned().unwrap_or_default(),
                row.get(8).cloned().unwrap_or_default(),
                average(5),
                average(6),
                average(7),
            ]));
        }
    }
    Ok(players)
}

fn fetch_goalies(league: League, url: &str, standings_teams: &[String]) -> Result<Vec<Record>> {
    let body = http_client()?.get(url).send()?.error_for_status()?.text()?;
    let document = Html::parse_document(&body);
    let table_sel = Selector::parse("table").unwrap();
    let row_sel = Selector::parse("tr").unwrap();
    let cell_sel = Selector::parse("th, td").unwrap();
    let page_teams = extract_page_teams(&document, standings_teams);

    let mut goalie_tables: Vec<(String, Vec<Vec<String>>, [usize; 6])> = Vec::new();
    let mut seen_goalies = std::collections::HashSet::new();
    for table in document.select(&table_sel) {
        let rows = extract_direct_table_rows(table, &row_sel, &cell_sel);
        if rows.len() > 60 {
            continue;
        }
        let header_pos = rows.iter().position(|row| {
            let h: Vec<String> = row.iter().map(|s| s.to_ascii_lowercase()).collect();
            ["name", "svs", "sog", "svs%", "w"]
                .iter()
                .all(|key| h.iter().any(|item| item == key))
        });
        let Some(header_pos) = header_pos else {
            continue;
        };
        let h: Vec<String> = rows[header_pos]
            .iter()
            .map(|s| s.to_ascii_lowercase())
            .collect();
        let find = |key: &str| h.iter().position(|item| item == key);
        let indices = [
            find("name").unwrap(),
            find("gpi")
                .or_else(|| find("gp"))
                .context("Saknar spelade matcher i målvaktsstatistiken")?,
            find("sog").unwrap(),
            find("svs%").unwrap(),
            find("w").unwrap(),
            find("svs").unwrap(),
        ];
        let name = rows
            .iter()
            .skip(header_pos + 1)
            .find_map(|row| row.get(indices[0]).filter(|n| !n.is_empty()).cloned());
        let Some(first_name) = name else {
            continue;
        };
        if seen_goalies.insert(first_name.clone()) {
            goalie_tables.push((
                first_name,
                rows.into_iter().skip(header_pos + 1).collect(),
                indices,
            ));
        }
    }
    if goalie_tables.is_empty() {
        anyhow::bail!("Hittade inga målvaktstabeller");
    }

    let mut goalies = Vec::new();
    for (team_index, (_, rows, indices)) in goalie_tables
        .into_iter()
        .take(standings_teams.len())
        .enumerate()
    {
        let team = page_teams
            .get(team_index)
            .or_else(|| standings_teams.get(team_index))
            .with_context(|| {
                format!(
                    "Kunde inte koppla målvaktslistan till {}-lagen",
                    league.name()
                )
            })?;
        for row in rows {
            let value = |index: usize| row.get(index).cloned().unwrap_or_default();
            if row.len() <= *indices.iter().max().unwrap() {
                continue;
            }
            let name = value(indices[0]);
            if name.is_empty() || name.eq_ignore_ascii_case("name") {
                continue;
            }
            goalies.push(Record(vec![
                (goalies.len() + 1).to_string(),
                name,
                team.clone(),
                value(indices[1]),
                value(indices[2]),
                value(indices[3]),
                value(indices[4]),
                value(indices[5]),
            ]));
        }
    }
    Ok(goalies)
}

fn normalize_standings(rows: Vec<Record>, team_count: usize) -> Vec<Record> {
    let mut expected_rank = 1usize;
    rows.into_iter()
        .filter_map(|row| {
            let rank = row.0.first()?.parse::<usize>().ok()?;
            Some((rank, row))
        })
        .take_while(|(rank, _)| {
            if *rank == expected_rank && expected_rank <= team_count {
                expected_rank += 1;
                true
            } else {
                false
            }
        })
        .map(|(_, row)| {
            let c = &row.0;
            let (goals_for, goals_against, goal_diff, points) = if c.len() >= 9 {
                let (for_goals, against_and_diff) = c[6].split_once(':').unwrap_or((&c[6], ""));
                let against = against_and_diff.split_whitespace().next().unwrap_or("—");
                (
                    for_goals.trim().to_owned(),
                    against.to_owned(),
                    c[7].clone(),
                    c[8].clone(),
                )
            } else if c.len() >= 8 {
                ("—".to_owned(), "—".to_owned(), c[6].clone(), c[7].clone())
            } else {
                (
                    "—".to_owned(),
                    "—".to_owned(),
                    "—".to_owned(),
                    "—".to_owned(),
                )
            };
            let games = c[2].parse::<f64>().unwrap_or_default();
            let points_avg = points
                .parse::<f64>()
                .ok()
                .map(|points| {
                    if games > 0.0 {
                        format!("{:.2}", points / games)
                    } else {
                        "0.00".to_owned()
                    }
                })
                .unwrap_or_else(|| "—".to_owned());
            Record(vec![
                c[0].clone(),
                c[1].clone(),
                c[2].clone(),
                c[3].clone(),
                c[4].clone(),
                c[5].clone(),
                goals_for,
                goals_against,
                goal_diff,
                points,
                points_avg,
            ])
        })
        .collect()
}

fn is_date(value: &str) -> bool {
    let date = value.get(..10).unwrap_or("");
    date.len() == 10
        && date.as_bytes()[4] == b'-'
        && date.as_bytes()[7] == b'-'
        && date
            .chars()
            .enumerate()
            .all(|(i, c)| matches!(i, 4 | 7) || c.is_ascii_digit())
}

fn is_time(value: &str) -> bool {
    let Some((hours, minutes)) = value.split_once(':') else {
        return false;
    };
    hours.len() == 2
        && minutes.len() == 2
        && hours.chars().all(|ch| ch.is_ascii_digit())
        && minutes.chars().all(|ch| ch.is_ascii_digit())
}

fn parse_score(value: &str) -> Option<(u16, u16)> {
    let (home, away) = value.split_once('-')?;
    Some((home.trim().parse().ok()?, away.trim().parse().ok()?))
}

fn is_score(value: &str) -> bool {
    parse_score(value).is_some()
}

fn is_overtime_or_shootout(details: &str) -> bool {
    let period_scores = details
        .split([',', '(', ')'])
        .map(str::trim)
        .filter(|part| is_score(part))
        .count();
    if period_scores >= 4 {
        return true;
    }
    details
        .split(|ch: char| !ch.is_alphanumeric())
        .any(|token| {
            matches!(
                token.to_ascii_lowercase().as_str(),
                "ot" | "so" | "gws" | "öt" | "str" | "sd"
            )
        })
}

/// Bygger en fristående tabell på lagens tio senast spelade matcher.
fn build_last_ten_table(standings: &[Record], games: &[Record]) -> Vec<Record> {
    #[derive(Clone)]
    struct Resultat {
        date: String,
        index: usize,
        points: u8,
        category: usize, // V, ÖV, ÖF, F
        goals_for: u16,
        goals_against: u16,
    }

    let mut by_team: std::collections::HashMap<String, Vec<Resultat>> = standings
        .iter()
        .filter_map(|row| row.0.get(1).cloned())
        .map(|team| (team, Vec::new()))
        .collect();

    for (index, game) in games.iter().enumerate() {
        let Some((home, away)) = game.0.get(1).and_then(|matchup| matchup.split_once(" - ")) else {
            continue;
        };
        let Some((home_goals, away_goals)) = game.0.get(2).and_then(|score| parse_score(score))
        else {
            continue;
        };
        let extra_time = game
            .0
            .get(3)
            .is_some_and(|details| is_overtime_or_shootout(details));
        let (home_points, away_points, home_category, away_category) =
            match home_goals.cmp(&away_goals) {
                std::cmp::Ordering::Greater if extra_time => (2, 1, 1, 2),
                std::cmp::Ordering::Greater => (3, 0, 0, 3),
                std::cmp::Ordering::Less if extra_time => (1, 2, 2, 1),
                std::cmp::Ordering::Less => (0, 3, 3, 0),
                std::cmp::Ordering::Equal => (1, 1, 1, 1),
            };
        let date = game.0.first().cloned().unwrap_or_default();
        if let Some(results) = by_team.get_mut(home.trim()) {
            results.push(Resultat {
                date: date.clone(),
                index,
                points: home_points,
                category: home_category,
                goals_for: home_goals,
                goals_against: away_goals,
            });
        }
        if let Some(results) = by_team.get_mut(away.trim()) {
            results.push(Resultat {
                date,
                index,
                points: away_points,
                category: away_category,
                goals_for: away_goals,
                goals_against: home_goals,
            });
        }
    }

    let mut rows = Vec::new();
    for (original_rank, standing) in standings.iter().enumerate() {
        let team = standing.0.get(1).cloned().unwrap_or_default();
        let mut results = by_team.remove(&team).unwrap_or_default();
        results.sort_by(|a, b| a.date.cmp(&b.date).then(a.index.cmp(&b.index)));
        let recent = &results[results.len().saturating_sub(10)..];
        let mut counts = [0usize; 4];
        let mut points = 0u32;
        let mut goals_for = 0u32;
        let mut goals_against = 0u32;
        for result in recent {
            counts[result.category] += 1;
            points += u32::from(result.points);
            goals_for += u32::from(result.goals_for);
            goals_against += u32::from(result.goals_against);
        }
        rows.push((
            team,
            recent.len(),
            counts,
            goals_for,
            goals_against,
            points,
            original_rank,
        ));
    }
    rows.sort_by(|a, b| {
        b.5.cmp(&a.5)
            .then((b.3 as i64 - b.4 as i64).cmp(&(a.3 as i64 - a.4 as i64)))
            .then(b.3.cmp(&a.3))
            .then(a.6.cmp(&b.6))
    });
    rows.into_iter()
        .enumerate()
        .map(|(index, (team, gp, counts, gf, ga, points, _))| {
            Record(vec![
                (index + 1).to_string(),
                team,
                gp.to_string(),
                counts[0].to_string(),
                counts[1].to_string(),
                counts[2].to_string(),
                counts[3].to_string(),
                format!("{gf}-{ga}"),
                (gf as i64 - ga as i64).to_string(),
                points.to_string(),
            ])
        })
        .collect()
}

fn all_season_games(rows: Vec<Record>) -> (Vec<Record>, usize) {
    let mut matches = Vec::new();
    let mut first_upcoming = None;
    let mut current_date = String::new();

    for row in rows {
        if row.0.is_empty() {
            continue;
        }
        let offset = if is_date(&row.0[0]) {
            current_date = row.0[0].chars().take(10).collect();
            1
        } else {
            0
        };
        if current_date.is_empty() || row.0.len() <= offset + 1 {
            continue;
        }
        // Schedule pages group games underneath a date row. Some seasons instead
        // repeat the date on every game row, which the offset handles as well.
        let date = current_date.clone();
        let has_time = row
            .0
            .get(offset)
            .is_some_and(|value| value.contains(':') && value.len() <= 5);
        let game_index = offset + usize::from(has_time);
        let score_index = row
            .0
            .iter()
            .enumerate()
            .skip(game_index + 1)
            .find(|(_, value)| is_score(value))
            .map(|(i, _)| i);
        let game_end = score_index.unwrap_or_else(|| row.0.len().saturating_sub(1));
        let team_names = row
            .0
            .iter()
            .take(game_end)
            .skip(game_index)
            .filter_map(|value| {
                let value = value.trim();
                let value = if let (Some(date), Some(rest)) = (value.get(..10), value.get(10..)) {
                    if is_date(date) { rest } else { value }
                } else {
                    value
                };
                let cleaned = value
                    .split_whitespace()
                    .filter(|part| !is_date(part) && !is_time(part))
                    .collect::<Vec<_>>()
                    .join(" ");
                if cleaned.is_empty() || matches!(cleaned.as_str(), "-" | "–" | "—") {
                    None
                } else {
                    Some(cleaned)
                }
            })
            .collect::<Vec<_>>();
        let game = if team_names.len() == 1 {
            if let Some((home, away)) = team_names[0].split_once(" - ") {
                format!("{home} - {away}")
            } else {
                team_names[0].clone()
            }
        } else if team_names.len() >= 2 {
            format!("{} - {}", team_names[0], team_names[1])
        } else {
            String::new()
        };
        let (score, details, played) = if let Some(index) = score_index {
            (
                row.0[index].clone(),
                row.0.get(index + 1).cloned().unwrap_or_default(),
                true,
            )
        } else {
            first_upcoming.get_or_insert(matches.len());
            (
                "—".to_owned(),
                row.0.last().cloned().unwrap_or_default(),
                false,
            )
        };
        let attendance = if played {
            // Schedule rows may include attendance as a numeric field after venue.
            row.0
                .iter()
                .skip(3)
                .find(|value| {
                    let digits = value.replace([',', '.', ' '], "");
                    digits.len() >= 3 && digits.chars().all(|ch| ch.is_ascii_digit())
                })
                .cloned()
                .unwrap_or_else(|| "—".to_owned())
        } else {
            "—".to_owned()
        };
        if game.chars().all(|ch| ch.is_ascii_digit() || ch == ':') {
            continue;
        }
        matches.push((
            date,
            Record(vec![current_date.clone(), game, score, details, attendance]),
        ));
    }
    let games = matches.into_iter().map(|(_, row)| row).collect::<Vec<_>>();
    let boundary = first_upcoming.unwrap_or(games.len());
    (games, boundary)
}

struct App {
    league: League,
    data: Data,
    seasons: Vec<Season>,
    season_index: usize,
    tab: usize,
    selected: usize,
    sort: Option<(usize, bool, bool)>,
    search_query: String,
    searching: bool,
    team_filter: String,
    selecting_team: bool,
    team_selection: usize,
    status: String,
    live_games: Vec<Record>,
    last_live_refresh: Instant,
}

impl App {
    fn filtered_players(&self) -> Vec<Record> {
        let search = self.search_query.to_lowercase();
        let team_filter = self.team_filter.to_lowercase();
        self.data
            .players
            .iter()
            .filter(|player| {
                let name_matches = player
                    .0
                    .get(1)
                    .is_some_and(|name| name.to_lowercase().contains(&search));
                let team_matches = player
                    .0
                    .get(2)
                    .is_some_and(|team| team.to_lowercase().contains(&team_filter));
                name_matches && team_matches
            })
            .cloned()
            .collect()
    }

    fn filtered_games(&self) -> Vec<Record> {
        let team_filter = self.team_filter.to_lowercase();
        self.data
            .games
            .iter()
            .filter(|game| {
                game.0
                    .get(1)
                    .is_some_and(|teams| teams.to_lowercase().contains(&team_filter))
            })
            .cloned()
            .collect()
    }
}

fn centered_rect(area: Rect, width: u16, height: u16) -> Rect {
    let w = width.min(area.width);
    let h = height.min(area.height);
    let x = area.x + area.width.saturating_sub(w) / 2;
    let y = area.y + area.height.saturating_sub(h) / 2;
    Rect::new(x, y, w, h)
}

fn select_league(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    selected_index: &mut usize,
    error_message: Option<&str>,
) -> Result<Option<League>> {
    loop {
        terminal.draw(|frame| {
            let area = frame.area();
            let extra_error = if error_message.is_some() { 4 } else { 0 };
            let box_area = centered_rect(area, 64, 15 + extra_error);
            frame.render_widget(Clear, box_area);

            let block = Block::default()
                .title(" HOCKEY STATS · Välj serie ")
                .borders(Borders::ALL)
                .border_style(Style::default().fg(Color::Cyan));
            let inner = block.inner(box_area);
            frame.render_widget(block, box_area);

            let mut lines = vec![
                Line::from(""),
                Line::from(Span::styled(
                    "Välj vilken serie du vill se statistik från:",
                    Style::default()
                        .fg(Color::White)
                        .add_modifier(Modifier::BOLD),
                )),
                Line::from(""),
            ];

            for (idx, league) in LEAGUES.iter().enumerate() {
                let is_selected = idx == *selected_index;
                let marker = if is_selected { "▶" } else { " " };
                let default_tag = if idx == 0 { " (standard)" } else { "" };
                let text = format!(
                    " {marker} {}. {:<18} — {}{} ",
                    idx + 1,
                    league.name(),
                    league.description(),
                    default_tag
                );
                let style = if is_selected {
                    Style::default()
                        .fg(Color::Black)
                        .bg(Color::LightCyan)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(Color::White)
                };
                lines.push(Line::from(Span::styled(text, style)));
            }

            if let Some(err) = error_message {
                lines.push(Line::from(""));
                lines.push(Line::from(Span::styled(
                    format!("Fel: {err}"),
                    Style::default().fg(Color::Red),
                )));
            }

            lines.push(Line::from(""));
            lines.push(Line::from(Span::styled(
                "↑/↓ eller j/k välj · 1-3 snabbval · Enter öppna · q/Esc avsluta",
                Style::default().fg(Color::Gray),
            )));

            frame.render_widget(
                Paragraph::new(lines)
                    .alignment(Alignment::Left)
                    .wrap(Wrap { trim: false }),
                inner,
            );
        })?;

        if event::poll(Duration::from_millis(250))?
            && let Event::Key(key) = event::read()?
        {
            if key.kind != KeyEventKind::Press {
                continue;
            }
            match key.code {
                KeyCode::Char('q') | KeyCode::Esc => return Ok(None),
                KeyCode::Up | KeyCode::Char('k') => {
                    *selected_index = (*selected_index + LEAGUES.len() - 1) % LEAGUES.len();
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    *selected_index = (*selected_index + 1) % LEAGUES.len();
                }
                KeyCode::Enter => return Ok(Some(LEAGUES[*selected_index])),
                KeyCode::Char('1') => {
                    *selected_index = 0;
                    return Ok(Some(LEAGUES[0]));
                }
                KeyCode::Char('2') => {
                    *selected_index = 1;
                    return Ok(Some(LEAGUES[1]));
                }
                KeyCode::Char('3') => {
                    *selected_index = 2;
                    return Ok(Some(LEAGUES[2]));
                }
                _ => {}
            }
        }
    }
}

fn draw_loading(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    league: League,
) -> Result<()> {
    terminal.draw(|frame| {
        let box_area = centered_rect(frame.area(), 56, 7);
        frame.render_widget(Clear, box_area);
        let block = Block::default()
            .title(" HOCKEY STATS ")
            .borders(Borders::ALL)
            .border_style(Style::default().fg(Color::Cyan));
        let inner = block.inner(box_area);
        frame.render_widget(block, box_area);
        let text = vec![
            Line::from(""),
            Line::from(Span::styled(
                format!("Hämtar statistik för {}...", league.name()),
                Style::default()
                    .fg(Color::LightCyan)
                    .add_modifier(Modifier::BOLD),
            )),
        ];
        frame.render_widget(Paragraph::new(text).alignment(Alignment::Center), inner);
    })?;
    Ok(())
}

fn sort_records(
    records: &mut [Record],
    col: usize,
    descending: bool,
    by_team: bool,
    strip_percent: bool,
) {
    records.sort_by(|a, b| {
        let parse = |rec: &Record| {
            rec.0
                .get(col)
                .and_then(|v| {
                    let s = if strip_percent {
                        v.trim_end_matches('%')
                    } else {
                        v.as_str()
                    };
                    s.parse::<f64>().ok()
                })
                .unwrap_or_default()
        };
        let av = parse(a);
        let bv = parse(b);
        let metric = if descending {
            bv.total_cmp(&av)
        } else {
            av.total_cmp(&bv)
        };
        if by_team {
            a.0.get(2).cmp(&b.0.get(2)).then(metric)
        } else {
            metric
        }
    });
    for (rank, row) in records.iter_mut().enumerate() {
        if !row.0.is_empty() {
            row.0[0] = (rank + 1).to_string();
        }
    }
}

fn next_sort_direction(current: Option<(usize, bool, bool)>, col: usize, by_team: bool) -> bool {
    match current {
        Some((old_col, desc, old_team)) if old_col == col && old_team == by_team => !desc,
        _ => true,
    }
}

fn run_stats_ui(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    league: League,
    data: Data,
    seasons: Vec<Season>,
    season_index: usize,
) -> Result<UiExit> {
    let initial_game = data.games_boundary;
    let mut app = App {
        league,
        data,
        seasons,
        season_index,
        tab: 0,
        selected: initial_game,
        sort: None,
        search_query: String::new(),
        searching: false,
        team_filter: String::new(),
        selecting_team: false,
        team_selection: 0,
        status: "Redo.".into(),
        live_games: Vec::new(),
        last_live_refresh: Instant::now(),
    };
    loop {
        if app.tab == 5 && app.last_live_refresh.elapsed() >= Duration::from_secs(30) {
            let teams: Vec<String> = app
                .data
                .standings
                .iter()
                .filter_map(|row| row.0.get(1).cloned())
                .collect();
            match fetch_live_games(&app.seasons[app.season_index].id, &teams) {
                Ok(games) => {
                    app.live_games = games;
                    app.status = format!(
                        "Live uppdaterad · {} pågående matcher",
                        app.live_games.len()
                    );
                }
                Err(error) => app.status = format!("Liveuppdatering misslyckades: {error:#}"),
            }
            app.last_live_refresh = Instant::now();
        }
        terminal.draw(|frame| {
            let area = frame.area();
            let chunks = Layout::default()
                .direction(Direction::Vertical)
                .constraints([
                    Constraint::Length(3),
                    Constraint::Min(5),
                    Constraint::Length(3),
                ])
                .split(area);
            let tabs = [
                "MATCHER",
                "SPELARE",
                app.league.table_tab_label(),
                "MÅLVAKTER",
                "SENASTE 10",
                "LIVE",
            ]
            .iter()
            .enumerate()
            .map(|(i, label)| {
                if i == app.tab {
                    format!("  [{label}]  ")
                } else {
                    format!("   {label}   ")
                }
            })
            .collect::<String>();
            frame.render_widget(
                Paragraph::new(Line::from(vec![
                    Span::styled(
                        app.league.badge(),
                        Style::default()
                            .fg(Color::Black)
                            .bg(Color::LightCyan)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        format!("  {}  ", app.data.season),
                        Style::default()
                            .fg(Color::White)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(tabs, Style::default().fg(Color::Cyan)),
                ]))
                .block(Block::default().borders(Borders::BOTTOM)),
                chunks[0],
            );
            let filtered_players = app.filtered_players();
            let filtered_games = app.filtered_games();
            let (headers, records): (Vec<&str>, &Vec<Record>) = match app.tab {
                0 => (
                    vec!["Datum", "Match", "Resultat", "Arena / perioder", "Publik"],
                    &filtered_games,
                ),
                1 => (
                    vec![
                        "#", "Spelare", "Lag", "GP", "G", "A", "P", "+/-", "PIM", "G/MP", "A/MP",
                        "P/MP",
                    ],
                    &filtered_players,
                ),
                2 => (
                    vec![
                        "#",
                        "Lag",
                        "SP",
                        "V",
                        "O",
                        "F",
                        "Gjorda",
                        "Insläppta",
                        "Målskillnad",
                        "P",
                        "P/MP",
                    ],
                    &app.data.standings,
                ),
                3 => (
                    vec![
                        "#",
                        "Målvakt",
                        "Lag",
                        "GP",
                        "Skott emot",
                        "Räddnings%",
                        "Vinster",
                        "Räddade skott",
                    ],
                    &app.data.goalies,
                ),
                4 => (
                    vec!["#", "Lag", "SP", "V", "ÖV", "ÖF", "F", "GM-IM", "MS", "P"],
                    &app.data.last_ten,
                ),
                _ => (
                    vec!["Match", "Ställning", "Period / tid"],
                    &app.live_games,
                ),
            };
            let widths = match app.tab {
                0 => vec![
                    Constraint::Length(18),
                    Constraint::Min(28),
                    Constraint::Length(12),
                    Constraint::Min(20),
                    Constraint::Length(9),
                ],
                1 => vec![
                    Constraint::Length(5),
                    Constraint::Fill(1),
                    Constraint::Length(22),
                    Constraint::Length(5),
                    Constraint::Length(5),
                    Constraint::Length(5),
                    Constraint::Length(5),
                    Constraint::Length(5),
                    Constraint::Length(5),
                    Constraint::Length(6),
                    Constraint::Length(6),
                    Constraint::Length(6),
                ],
                2 => vec![
                    Constraint::Length(5),
                    Constraint::Min(26),
                    Constraint::Length(5),
                    Constraint::Length(5),
                    Constraint::Length(5),
                    Constraint::Length(5),
                    Constraint::Length(8),
                    Constraint::Length(11),
                    Constraint::Length(11),
                    Constraint::Length(5),
                    Constraint::Length(7),
                ],
                3 => vec![
                    Constraint::Length(5),
                    Constraint::Fill(1),
                    Constraint::Length(22),
                    Constraint::Length(5),
                    Constraint::Length(11),
                    Constraint::Length(11),
                    Constraint::Length(8),
                    Constraint::Length(13),
                ],
                4 => vec![
                    Constraint::Length(5),
                    Constraint::Min(26),
                    Constraint::Length(5),
                    Constraint::Length(5),
                    Constraint::Length(5),
                    Constraint::Length(5),
                    Constraint::Length(5),
                    Constraint::Length(9),
                    Constraint::Length(5),
                    Constraint::Length(5),
                ],
                _ => vec![
                    Constraint::Min(35),
                    Constraint::Length(12),
                    Constraint::Min(24),
                ],
            };
            let separators = app.league.standings_separators();
            let mut rows = Vec::with_capacity(records.len() + separators.len());
            for (record_index, r) in records.iter().enumerate() {
                if app.tab == 2 && separators.contains(&record_index) {
                    let separator = widths
                        .iter()
                        .map(|_| {
                            Cell::from("─".repeat(32)).style(Style::default().fg(Color::DarkGray))
                        })
                        .collect::<Vec<_>>();
                    rows.push(Row::new(separator));
                }
                let cells =
                    r.0.iter()
                        .enumerate()
                        .map(|(index, value)| {
                            if app.tab == 0 && index == 1 && !app.team_filter.is_empty() {
                                let selected_style = Style::default()
                                    .fg(Color::Black)
                                    .bg(Color::Yellow)
                                    .add_modifier(Modifier::BOLD);
                                if let Some((home, away)) = value.split_once(" - ") {
                                    return Cell::from(Line::from(vec![
                                        Span::styled(home.to_owned(), if home == app.team_filter { selected_style } else { Style::default() }),
                                        Span::raw(" - "),
                                        Span::styled(away.to_owned(), if away == app.team_filter { selected_style } else { Style::default() }),
                                    ]));
                                }
                            }
                            let cell = Cell::from(value.clone());
                            if (app.tab == 1 || app.tab == 2 || app.tab == 3)
                                && app.sort.is_some_and(|(col, _, _)| col == index)
                            {
                                cell.style(Style::default().add_modifier(Modifier::BOLD))
                            } else {
                                cell
                            }
                        })
                        .collect::<Vec<_>>();
                rows.push(Row::new(cells));
            }
            let player_title = format!(
                " SPELARE ({}) {} ",
                filtered_players.len(),
                if app.team_filter.is_empty() {
                    "alla lag".to_owned()
                } else {
                    app.team_filter.clone()
                }
            );
            let standings_title = format!(" {} · grundserien ", app.league.table_tab_label());
            let goalies_title = format!(" MÅLVAKTER · {} ", app.league.name());
            let title = match app.tab {
                0 => " MATCHER · hela säsongen · start vid senaste/kommande ",
                1 => player_title.as_str(),
                2 => standings_title.as_str(),
                3 => goalies_title.as_str(),
                4 => " SENASTE 10 OMGÅNGARNA · formtabell ",
                _ => " LIVE · pågående matcher · uppdateras var 30:e sekund ",
            };
            let header = Row::new(
                headers
                    .iter()
                    .enumerate()
                    .map(|(index, label)| {
                        let cell = Cell::from(*label);
                        if (app.tab == 1 || app.tab == 2 || app.tab == 3)
                            && app.sort.is_some_and(|(col, _, _)| col == index)
                        {
                            cell.style(
                                Style::default()
                                    .fg(Color::Yellow)
                                    .add_modifier(Modifier::BOLD),
                            )
                        } else {
                            cell.style(
                                Style::default()
                                    .fg(Color::Cyan)
                                    .add_modifier(Modifier::BOLD),
                            )
                        }
                    })
                    .collect::<Vec<_>>(),
            );
            let table = Table::new(rows, widths)
                .header(header)
                .block(Block::default().title(title).borders(Borders::ALL))
                .row_highlight_style(
                    Style::default()
                        .bg(Color::DarkGray)
                        .add_modifier(Modifier::BOLD),
                );
            let mut state = TableState::default();
            if !records.is_empty() {
                let selected = app.selected.min(records.len() - 1);
                let separators_before = if app.tab == 2 {
                    separators
                        .iter()
                        .filter(|boundary| selected >= **boundary)
                        .count()
                } else {
                    0
                };
                state.select(Some(selected + separators_before));
            }
            frame.render_stateful_widget(table, chunks[1], &mut state);
            let footer = if app.searching {
                Line::from(vec![
                    Span::styled(
                        "Sök spelare: ",
                        Style::default()
                            .fg(Color::Yellow)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        format!("{}▏", app.search_query),
                        Style::default()
                            .fg(Color::White)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        "  Enter: klart  Esc: rensa/avbryt",
                        Style::default().fg(Color::Gray),
                    ),
                ])
            } else {
                Line::from(Span::styled(&app.status, Style::default().fg(Color::White)))
            };
            let side_help = match app.tab {
                0 => "t välj lag för matcher",
                1 => "/ namn | t välj lag | g/a/p/x stats | i PIM | m/b/e snitt (versaler = lagvis)",
                2 => "Sortera: p poäng | s poängsnitt (tryck igen för omvänd ordning)",
                3 => "g GP | s skott emot | v räddnings% | w vinster | c räddade (versaler = lagvis)",
                4 => "Poäng från varje lags 10 senast spelade matcher · ÖV/ÖF = övertidsvinst/förlust",
                _ => "Pågående matcher · uppdateras automatiskt var 30:e sekund",
            };
            let help_lines = vec![
                footer,
                Line::from(Span::styled(
                    "Tab flikar | ↑↓ navigera | PgUp/PgDn säsong | r uppdatera | Backspace byt serie | q avsluta",
                    Style::default().fg(Color::Gray),
                )),
                Line::from(Span::styled(side_help, Style::default().fg(Color::Cyan))),
            ];
            frame.render_widget(Paragraph::new(help_lines), chunks[2]);
            if app.selecting_team {
                let teams: Vec<String> = std::iter::once("Alla lag".to_owned())
                    .chain(app.data.standings.iter().filter_map(|row| row.0.get(1).cloned()))
                    .collect();
                let popup = centered_rect(area, 46, (teams.len() as u16 + 2).min(area.height));
                frame.render_widget(Clear, popup);
                let items = teams.iter().map(|team| ListItem::new(team.as_str())).collect::<Vec<_>>();
                let list = List::new(items)
                    .block(Block::default().title(" Välj lag ").borders(Borders::ALL))
                    .highlight_style(Style::default().bg(Color::DarkGray).add_modifier(Modifier::BOLD));
                let mut state = ListState::default();
                state.select(Some(app.team_selection.min(teams.len().saturating_sub(1))));
                frame.render_stateful_widget(list, popup, &mut state);
            }
        })?;
        if event::poll(Duration::from_millis(250))?
            && let Event::Key(key) = event::read()?
        {
            if key.kind != KeyEventKind::Press {
                continue;
            }
            if app.searching {
                match key.code {
                    KeyCode::Esc => {
                        app.search_query.clear();
                        app.searching = false;
                        app.selected = 0;
                        app.status = "Sökningen rensad.".into();
                    }
                    KeyCode::Enter => {
                        app.searching = false;
                        app.selected = 0;
                    }
                    KeyCode::Backspace => {
                        app.search_query.pop();
                        app.selected = 0;
                    }
                    KeyCode::Char(c) => {
                        app.search_query.push(c);
                        app.selected = 0;
                    }
                    _ => {}
                }
                continue;
            }
            if app.selecting_team {
                let team_count = app.data.standings.len() + 1;
                match key.code {
                    KeyCode::Esc => app.selecting_team = false,
                    KeyCode::Up | KeyCode::Char('k') => {
                        app.team_selection = app.team_selection.saturating_sub(1)
                    }
                    KeyCode::Down | KeyCode::Char('j') => {
                        app.team_selection =
                            (app.team_selection + 1).min(team_count.saturating_sub(1))
                    }
                    KeyCode::Enter => {
                        app.team_filter = if app.team_selection == 0 {
                            String::new()
                        } else {
                            app.data.standings[app.team_selection - 1]
                                .0
                                .get(1)
                                .cloned()
                                .unwrap_or_default()
                        };
                        app.selecting_team = false;
                        app.selected = 0;
                        app.status = if app.team_filter.is_empty() {
                            "Visar alla lag.".into()
                        } else {
                            format!("Visar {}.", app.team_filter)
                        };
                    }
                    _ => {}
                }
                continue;
            }
            match key.code {
                KeyCode::Char('q') | KeyCode::Esc => return Ok(UiExit::Quit),
                KeyCode::Backspace => return Ok(UiExit::ChangeLeague),
                KeyCode::Char('/') if app.tab == 1 => {
                    app.searching = true;
                    app.search_query.clear();
                    app.selected = 0;
                }
                KeyCode::Char('t') if app.tab == 0 || app.tab == 1 => {
                    let teams: Vec<String> = std::iter::once(String::new())
                        .chain(
                            app.data
                                .standings
                                .iter()
                                .filter_map(|row| row.0.get(1).cloned()),
                        )
                        .collect();
                    app.team_selection = teams
                        .iter()
                        .position(|team| *team == app.team_filter)
                        .unwrap_or(0);
                    app.selecting_team = true;
                }
                KeyCode::Tab | KeyCode::Right => {
                    app.tab = (app.tab + 1) % 6;
                    app.selected = 0;
                    if app.tab == 5 {
                        app.last_live_refresh = Instant::now() - Duration::from_secs(30);
                    }
                }
                KeyCode::Left => {
                    app.tab = (app.tab + 5) % 6;
                    app.selected = 0;
                    if app.tab == 5 {
                        app.last_live_refresh = Instant::now() - Duration::from_secs(30);
                    }
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    let len = match app.tab {
                        0 => app.filtered_games().len(),
                        1 => app.filtered_players().len(),
                        2 => app.data.standings.len(),
                        3 => app.data.goalies.len(),
                        4 => app.data.last_ten.len(),
                        _ => app.live_games.len(),
                    };
                    app.selected = app.selected.saturating_add(1).min(len.saturating_sub(1));
                }
                KeyCode::Up | KeyCode::Char('k') => app.selected = app.selected.saturating_sub(1),
                KeyCode::PageUp | KeyCode::Char('[') | KeyCode::PageDown | KeyCode::Char(']') => {
                    let next = if matches!(key.code, KeyCode::PageUp | KeyCode::Char('[')) {
                        (app.season_index + 1).min(app.seasons.len().saturating_sub(1))
                    } else {
                        app.season_index.saturating_sub(1)
                    };
                    if next != app.season_index {
                        match fetch_data(app.league, &app.seasons[next]) {
                            Ok(data) => {
                                app.data = data;
                                app.season_index = next;
                                app.selected = app.data.games_boundary;
                                app.sort = None;
                                app.status = format!("Visar {}.", app.data.season);
                            }
                            Err(error) => app.status = format!("Kunde inte byta säsong: {error:#}"),
                        }
                    } else {
                        app.status = if matches!(key.code, KeyCode::PageUp | KeyCode::Char('[')) {
                            "Redan på den äldsta säsongen.".into()
                        } else {
                            "Redan på den nyaste säsongen.".into()
                        };
                    }
                }
                KeyCode::Char('r') if app.tab == 5 => {
                    let teams: Vec<String> = app
                        .data
                        .standings
                        .iter()
                        .filter_map(|row| row.0.get(1).cloned())
                        .collect();
                    match fetch_live_games(&app.seasons[app.season_index].id, &teams) {
                        Ok(games) => {
                            app.live_games = games;
                            app.status = format!(
                                "Live uppdaterad · {} pågående matcher",
                                app.live_games.len()
                            );
                        }
                        Err(error) => {
                            app.status = format!("Liveuppdatering misslyckades: {error:#}")
                        }
                    }
                    app.last_live_refresh = Instant::now();
                }
                KeyCode::Char('r') => {
                    match fetch_data(app.league, &app.seasons[app.season_index]) {
                        Ok(data) => {
                            app.data = data;
                            app.selected = app.data.games_boundary;
                            app.sort = None;
                            app.status = "Data uppdaterad.".into();
                        }
                        Err(error) => app.status = format!("Uppdatering misslyckades: {error:#}"),
                    }
                }
                KeyCode::Char('g')
                | KeyCode::Char('s')
                | KeyCode::Char('v')
                | KeyCode::Char('w')
                | KeyCode::Char('c')
                | KeyCode::Char('G')
                | KeyCode::Char('S')
                | KeyCode::Char('V')
                | KeyCode::Char('W')
                | KeyCode::Char('C')
                    if app.tab == 3 =>
                {
                    let (col, by_team) = match key.code {
                        KeyCode::Char('g') => (3, false),
                        KeyCode::Char('s') => (4, false),
                        KeyCode::Char('v') => (5, false),
                        KeyCode::Char('w') => (6, false),
                        KeyCode::Char('c') => (7, false),
                        KeyCode::Char('G') => (3, true),
                        KeyCode::Char('S') => (4, true),
                        KeyCode::Char('V') => (5, true),
                        KeyCode::Char('W') => (6, true),
                        _ => (7, true),
                    };
                    let descending = next_sort_direction(app.sort, col, by_team);
                    sort_records(&mut app.data.goalies, col, descending, by_team, true);
                    app.sort = Some((col, descending, by_team));
                    app.selected = 0;
                    let stat = match col {
                        3 => "spelade matcher",
                        4 => "skott emot",
                        5 => "räddningsprocent",
                        6 => "vinster",
                        _ => "räddade skott",
                    };
                    app.status = format!(
                        "Sorterat {} {stat} {}.",
                        if by_team { "lagvis på" } else { "på" },
                        if descending { "fallande" } else { "stigande" }
                    );
                }
                KeyCode::Char('p') | KeyCode::Char('s') if app.tab == 2 => {
                    let col = if key.code == KeyCode::Char('p') {
                        9
                    } else {
                        10
                    };
                    let descending = next_sort_direction(app.sort, col, false);
                    sort_records(&mut app.data.standings, col, descending, false, false);
                    app.sort = Some((col, descending, false));
                    app.selected = 0;
                    app.status = format!(
                        "Sorterat {} {}.",
                        if col == 9 {
                            "på poäng"
                        } else {
                            "på poängsnitt"
                        },
                        if descending { "fallande" } else { "stigande" }
                    );
                }
                KeyCode::Char('g')
                | KeyCode::Char('a')
                | KeyCode::Char('p')
                | KeyCode::Char('x')
                | KeyCode::Char('m')
                | KeyCode::Char('b')
                | KeyCode::Char('e')
                | KeyCode::Char('i')
                | KeyCode::Char('G')
                | KeyCode::Char('A')
                | KeyCode::Char('P')
                | KeyCode::Char('X')
                | KeyCode::Char('M')
                | KeyCode::Char('B')
                | KeyCode::Char('E')
                | KeyCode::Char('I')
                    if app.tab == 1 =>
                {
                    let (col, by_team) = match key.code {
                        KeyCode::Char('g') => (4, false),
                        KeyCode::Char('a') => (5, false),
                        KeyCode::Char('p') => (6, false),
                        KeyCode::Char('x') => (7, false),
                        KeyCode::Char('i') => (8, false),
                        KeyCode::Char('m') => (9, false),
                        KeyCode::Char('b') => (10, false),
                        KeyCode::Char('e') => (11, false),
                        KeyCode::Char('G') => (4, true),
                        KeyCode::Char('A') => (5, true),
                        KeyCode::Char('P') => (6, true),
                        KeyCode::Char('X') => (7, true),
                        KeyCode::Char('I') => (8, true),
                        KeyCode::Char('M') => (9, true),
                        KeyCode::Char('B') => (10, true),
                        _ => (11, true),
                    };
                    let descending = next_sort_direction(app.sort, col, by_team);
                    sort_records(&mut app.data.players, col, descending, by_team, false);
                    app.sort = Some((col, descending, by_team));
                    app.selected = 0;
                    let category = match col {
                        4 => "mål",
                        5 => "assist",
                        6 => "poäng",
                        7 => "+/-",
                        8 => "utvisningsminuter",
                        9 => "mål per match",
                        10 => "assist per match",
                        _ => "poäng per match",
                    };
                    app.status = format!(
                        "Sorterat {} {category} {}. Tryck samma tangent igen för motsatt ordning.",
                        if by_team { "lagvis på" } else { "globalt på" },
                        if descending { "fallande" } else { "stigande" }
                    );
                }
                _ => {}
            }
        }
    }
}

fn load_league(league: League) -> Result<(Vec<Season>, usize, Data)> {
    let current_id = current_league_id(league)?;
    let seasons = available_seasons(league, &current_id)?;
    let season_index = seasons
        .iter()
        .position(|season| season.id == current_id)
        .unwrap_or(0);
    let data = fetch_data(league, &seasons[season_index])?;
    Ok((seasons, season_index, data))
}

fn run_app(mut terminal: Terminal<CrosstermBackend<io::Stdout>>) -> Result<()> {
    let mut selected_index = 0;
    let mut last_error: Option<String> = None;

    loop {
        let Some(league) =
            select_league(&mut terminal, &mut selected_index, last_error.as_deref())?
        else {
            return Ok(());
        };
        last_error = None;
        draw_loading(&mut terminal, league)?;
        match load_league(league) {
            Ok((seasons, season_index, data)) => {
                match run_stats_ui(&mut terminal, league, data, seasons, season_index)? {
                    UiExit::Quit => return Ok(()),
                    UiExit::ChangeLeague => continue,
                }
            }
            Err(error) => {
                last_error = Some(format!("Kunde inte hämta {}: {error:#}", league.name()));
            }
        }
    }
}

fn main() -> Result<()> {
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let terminal = Terminal::new(CrosstermBackend::new(stdout))?;
    let result = run_app(terminal);
    disable_raw_mode()?;
    execute!(io::stdout(), LeaveAlternateScreen)?;
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_standing_row(rank: usize, team: &str) -> Record {
        Record(vec![
            rank.to_string(),
            team.to_owned(),
            "10".to_owned(),
            "6".to_owned(),
            "1".to_owned(),
            "3".to_owned(),
            "30:20 (10)".to_owned(),
            "10".to_owned(),
            "20".to_owned(),
        ])
    }

    #[test]
    fn league_order_is_shl_hockeyallsvenskan_sdhl() {
        assert_eq!(
            LEAGUES,
            [League::Shl, League::HockeyAllsvenskan, League::Sdhl]
        );
        assert_eq!(LEAGUES[0].name(), "SHL");
        assert_eq!(LEAGUES[1].name(), "HockeyAllsvenskan");
        assert_eq!(LEAGUES[2].name(), "SDHL");
    }

    #[test]
    fn normalize_standings_stops_before_home_table_for_sdhl() {
        let mut rows = (1..=9)
            .map(|rank| sample_standing_row(rank, &format!("Lag {rank}")))
            .collect::<Vec<_>>();
        rows.push(sample_standing_row(1, "Hemma 1"));

        let normalized = normalize_standings(rows, League::Sdhl.team_count());
        assert_eq!(normalized.len(), 9);
        assert_eq!(normalized[0].0[1], "Lag 1");
        assert_eq!(normalized[8].0[1], "Lag 9");
        assert_eq!(normalized[0].0[10], "2.00");
    }

    #[test]
    fn normalize_standings_limits_to_fourteen_teams_for_shl_and_hockeyallsvenskan() {
        let mut rows = (1..=14)
            .map(|rank| sample_standing_row(rank, &format!("Lag {rank}")))
            .collect::<Vec<_>>();
        rows.push(sample_standing_row(1, "Hemma 1"));

        for league in [League::Shl, League::HockeyAllsvenskan] {
            let normalized = normalize_standings(rows.clone(), league.team_count());
            assert_eq!(normalized.len(), 14);
            assert_eq!(normalized[13].0[1], "Lag 14");
        }
    }

    #[test]
    #[ignore = "kräver nätverksåtkomst till stats.swehockey.se"]
    fn fetch_all_leagues_live_smoke() -> Result<()> {
        for league in LEAGUES {
            let current_id = current_league_id(league)?;
            let seasons = available_seasons(league, &current_id)?;
            assert!(!seasons.is_empty(), "inga säsonger för {}", league.name());

            let season_index = seasons
                .iter()
                .position(|season| season.id == current_id)
                .unwrap_or(0);
            let data = fetch_data(league, &seasons[season_index])?;
            assert!(
                !data.standings.is_empty(),
                "standings tom för {} {}",
                league.name(),
                seasons[season_index].label
            );
            assert!(!data.games.is_empty(), "games tom för {}", league.name());
            assert!(
                !data.players.is_empty(),
                "players tom för {}",
                league.name()
            );
            assert!(
                !data.goalies.is_empty(),
                "goalies tom för {}",
                league.name()
            );

            let teams: Vec<String> = data
                .standings
                .iter()
                .filter_map(|row| row.0.get(1).cloned())
                .collect();
            let live = fetch_live_games(&current_id, &teams)?;
            println!(
                "{} ({}): {} lag, {} matcher, {} spelare, {} målvakter, {} live",
                league.name(),
                seasons[season_index].label,
                data.standings.len(),
                data.games.len(),
                data.players.len(),
                data.goalies.len(),
                live.len()
            );
        }
        Ok(())
    }
}
