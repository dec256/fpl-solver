import csv
import requests

OUTPUT_FILE = "fpl_rankings.csv"


def cost_millions(player: dict) -> float:
    return player["now_cost"] / 10


def pts_per_million(player: dict) -> float:
    cost = cost_millions(player)
    if cost <= 0:
        return 0.0
    return float(player["total_points"]) / cost


def player_cells(player: dict) -> list:
    cost = cost_millions(player)
    return [
        player["web_name"],
        float(player["points_per_game"]),
        cost,
        round(pts_per_million(player), 2),
    ]


def main():
    url = "https://fantasy.premierleague.com/api/bootstrap-static/"
    data = requests.get(url, timeout=30).json()
    elements = data["elements"]

    by_points = sorted(
        elements,
        key=lambda p: (-float(p["total_points"]), p["now_cost"]),
    )
    by_ppm = sorted(
        elements,
        key=lambda p: (-pts_per_million(p), p["now_cost"]),
    )
    by_cost = sorted(
        elements,
        key=lambda p: (p["now_cost"], -float(p["total_points"])),
    )

    headers = ["name", "ppg", "cost", "points/million"]
    spacer = ["", ""]

    rows = [
        ["BY TOTAL POINTS", "", "", ""]
        + spacer
        + ["BY POINTS/MILLION", "", "", ""]
        + spacer
        + ["BY COST", "", "", ""],
        headers + spacer + headers + spacer + headers,
    ]

    for p_pts, p_ppm, p_cost in zip(by_points, by_ppm, by_cost):
        rows.append(
            player_cells(p_pts)
            + spacer
            + player_cells(p_ppm)
            + spacer
            + player_cells(p_cost)
        )

    with open(OUTPUT_FILE, "w", newline="", encoding="utf-8") as f:
        writer = csv.writer(f)
        writer.writerows(rows)

    print(f"Wrote 3 side-by-side tables ({len(elements)} players) to {OUTPUT_FILE}.")


if __name__ == "__main__":
    main()