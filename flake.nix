{
  description = "FPL SHEET";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";
  };

  outputs = { self, nixpkgs }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
        "x86_64-darwin"
        "aarch64-darwin"
      ];
      forAllSystems = nixpkgs.lib.genAttrs systems;
    in
    {
      devShells = forAllSystems (system:
        let
          pkgs = nixpkgs.legacyPackages.${system};
          pythonEnv = pkgs.python3.withPackages (ps: with ps; [
            gspread
            google-auth
            requests
            pandas
          ]);
        in
        {
          default = pkgs.mkShell {
            packages = [
              pythonEnv
            ];

            shellHook = ''
              export FPL_SHEETS_ENV=1
              echo "FPL + Google Sheets Python shell ready."
            '';
          };
        });
    };
}
