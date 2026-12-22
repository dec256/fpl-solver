import pulp
import requests

data = requests.get(
    "https://fantasy.premierleague.com/api/bootstrap-static/", timeout=10
).json()
players = {p["id"]: p for p in data["elements"]}

# Placeholder projections: replace with your own
points = {i: float(p["ep_next"] or 0) for i, p in players.items()}

model = pulp.LpProblem("squad", pulp.LpMaximize)
pick = pulp.LpVariable.dicts("pick", players, cat="Binary")

model += pulp.lpSum(points[i] * pick[i] for i in players)
model += pulp.lpSum(players[i]["now_cost"] * pick[i] for i in players) <= 1000

for position, count in {1: 2, 2: 5, 3: 5, 4: 3}.items():
    model += pulp.lpSum(
        pick[i] for i in players if players[i]["element_type"] == position
    ) == count

for team in {p["team"] for p in players.values()}:
    model += pulp.lpSum(pick[i] for i in players if players[i]["team"] == team) <= 3

model.solve()
for i in players:
    if pick[i].value() > 0.5:
        print(players[i]["web_name"], points[i])
