import type {
  DataDashboard,
  DataDashboardSeed,
  DataDocument,
} from '../../types/dataDocument'

/** Seeds (template dashboards, naming their source table by name) into dashboards ready for
 * the data source's `dashboard.set`, once `document`'s tables exist to resolve
 * `sourceTableName` against. */
export function materializeDashboardSeeds(
  document: DataDocument,
  seeds: DataDashboardSeed[],
): DataDashboard[] {
  return seeds.map((seed) => {
    const table = document.tables?.find((item) => (
      item.name === seed.sourceTableName || item.title === seed.sourceTableName
    ))
    if (!table) {
      throw new Error(`Dashboard source table was not created: ${seed.sourceTableName}`)
    }
    const { sourceTableName: _sourceTableName, ...dashboard } = seed
    return {
      ...dashboard,
      sourceTableId: table.id,
    }
  })
}
